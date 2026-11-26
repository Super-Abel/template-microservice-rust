use domain::{Sample, SampleCreated};
use kit_authz::Permission;
use kit_core::{idempotency_key_reused, new_id, not_found, DomainError};

use crate::access::require;
use crate::ports::{Actor, CreateSampleResult, SampleUnitOfWork, StoredResponse};

pub async fn create_sample(
    uow: &mut (impl SampleUnitOfWork + ?Sized),
    actor: &Actor,
    name: &str,
    idempotency_key: &str,
    body_hash: &str,
) -> Result<CreateSampleResult, DomainError> {
    require(actor, Permission::SamplesWrite.as_str())?;
    if let Some(existing) = uow.replay(idempotency_key).await? {
        if existing.request_hash != body_hash {
            return Err(idempotency_key_reused());
        }
        let sample = uow
            .get(&existing.resource_id)
            .await?
            .ok_or_else(not_found)?;
        return Ok(CreateSampleResult {
            sample,
            replayed: true,
        });
    }
    let sample = Sample::create(new_id(), name)?;
    let stored = StoredResponse {
        key: idempotency_key.to_owned(),
        request_hash: body_hash.to_owned(),
        resource_id: sample.id.clone(),
    };
    let event = SampleCreated {
        event_id: new_id(),
        sample_id: sample.id.clone(),
        name: sample.name.clone(),
    };
    uow.insert(sample.clone(), event, stored).await?;
    Ok(CreateSampleResult {
        sample,
        replayed: false,
    })
}

pub async fn get_sample(
    uow: &(impl SampleUnitOfWork + ?Sized),
    actor: &Actor,
    id: &str,
) -> Result<Sample, DomainError> {
    require(actor, Permission::SamplesRead.as_str())?;
    uow.get(id).await?.ok_or_else(not_found)
}

/// One page and the cursor that follows it, `None` on the last page. `limit + 1` rows come
/// back from the port so the use case knows whether a next page exists.
pub async fn list_samples(
    uow: &(impl SampleUnitOfWork + ?Sized),
    actor: &Actor,
    after_id: Option<&str>,
    limit: i64,
) -> Result<(Vec<Sample>, Option<String>), DomainError> {
    require(actor, Permission::SamplesRead.as_str())?;
    let rows = uow.list(after_id, limit + 1).await?;
    let has_more = rows.len() as i64 > limit;
    let page = if has_more {
        rows[..limit as usize].to_vec()
    } else {
        rows
    };
    let next = if has_more {
        page.last().map(|sample| sample.id.clone())
    } else {
        None
    };
    Ok((page, next))
}

pub async fn update_sample(
    uow: &mut (impl SampleUnitOfWork + ?Sized),
    actor: &Actor,
    id: &str,
    name: &str,
    expected_version: u32,
) -> Result<Sample, DomainError> {
    require(actor, Permission::SamplesWrite.as_str())?;
    let mut sample = uow.get(id).await?.ok_or_else(not_found)?;
    sample.rename(name, expected_version)?;
    uow.save(sample.clone(), expected_version).await?;
    Ok(sample)
}

/// The domain check rejects a stale caller; `remove` carries the version again so a write
/// that landed between the read and the delete is refused rather than quietly overwritten.
pub async fn delete_sample(
    uow: &mut (impl SampleUnitOfWork + ?Sized),
    actor: &Actor,
    id: &str,
    expected_version: u32,
) -> Result<(), DomainError> {
    require(actor, Permission::SamplesWrite.as_str())?;
    let sample = uow.get(id).await?.ok_or_else(not_found)?;
    sample.assert_version(expected_version)?;
    uow.remove(id, expected_version).await
}
