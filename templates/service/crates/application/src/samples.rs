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
