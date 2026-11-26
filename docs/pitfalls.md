# Pitfalls already paid for

> Each entry is a KES Academy rule, attached to an ADR. No host address, account name, port or secret value appears here — those live in Vault or in a git-ignored file (AGENTS.md rule 2).

## Pinning comes before provisioning (ADR 0011)

`render.py` keeps only the services whose image is pinned for the target environment. Empty pins mean `services: []`, which means no vault-agent template, no per-service KV entry and no Postgres role. Per-service secrets therefore **cannot** be provisioned before the digests exist.

The order is: publish images → pin digests → provision per-service secrets → deploy. Planning "secrets per service" first is a dead end.

## Producing images deploys staging in the same gesture (ADR 0011)

The backend pipeline's `Promote` stage writes the pins into this repository and then runs `deploy.sh staging` over SSH. Building and publishing is not a neutral act: treat a merge to `main` in the backend as a staging deployment event. A branch publication carries no authorization to merge or to deploy.

The `Promote` and `Deploy` stages of this repository's own `Jenkinsfile` are parameterized and require `CONFIRMATION == 'PROMOTE staging'`, so a fast-forward of `main` here does not deploy by itself.

## Two clones of this repository live on the VM (ADR 0011)

One checkout is root-owned and unreadable to the operator account, including the age-encrypted Vault keys. The other is the one the backend pipeline deploys, owned by the deploy account, which is the account the `Promote` stage uses. Align the two (or merge them into one) before the first pipeline deployment, otherwise a hotfix applied to one is invisible to the other.

The rendered run directory can also hold a root-owned residue that produces a non-fatal `Permission denied` at render. Non-fatal does not mean silent: read the render output.

## Vault re-seals on every reboot (ADR 0011)

Vault uses Shamir keys. Every VM restart closes it and the agent enters a restart loop. Check `sealed` before blaming RAM or the application. Unseal with the existing keys through stdin.

Never reinitialize Vault, never wipe its volumes, never replace an age identity to unblock a deployment — the existing data and archives would become undecryptable. Verify and back up archives before any authorized migration.

## `vault.py` reads the run directory, not the checkout (ADR 0011)

`--base` must point at the run directory. Passing the repository checkout makes age decryption fail. There is **no `kv-get` command**: calling one returns empty output, which is easily misread as "absent". Verify an entry by the exit code of the dedicated command (`ghcr`: 0 present, 4 absent) and inventory keys with `LIST kes-academy/metadata/<env>`.

`kv-patch` merges **without validation**: an empty value is accepted silently and the failure only surfaces later, at `docker login` ("password is empty"). At the masked prompt the `account=token` pair is entered **in one go**; entering the prefix twice puts the token in the username field and leaves the password empty.

`kv-patch` and `make vault-secret KV=` take the path **under the mount**: `staging/m01-organizations`, not `kes-academy/staging/m01-organizations`. The mount prefix is added by `vault.py` itself, so repeating it writes a nested entry no service reads and the agent renders nothing for it. Confirm a credential reached the path services read by checking the rendered env file for the key name, never its value.

## GHCR: classic tokens only, and login is not authorization (ADR 0011)

GHCR does not accept fine-grained tokens. Packages belong to the organization, so a token whose *Resource owner* is a personal account is `denied` at pull **even when the login succeeds**. The pull token delivered by Vault and the push token used by CI are two distinct credentials with different scopes; they coexist and are not interchangeable.

Proof is a token exchange returning 200 for `pull` (or `pull,push`) and the package actually existing — not a successful login.

## Pruning can delete a database that is outside IaC (ADR 0011)

`docker compose --remove-orphans` removes containers this repository does not declare. A database once started by hand is an orphan from Compose's point of view. Inspect what is running before pruning, and declare a platform service in `services.yml` before relying on it.

## MongoDB 7 requires AVX, and a 4.4 data directory is refused (ADR 0011)

MongoDB 5+ requires AVX on the CPU; without that flag 4.4 is the only executable option, and 4.4 is out of support. Check the CPU flags and the support status before pinning an infrastructure dependency — do not reproduce whatever the live container happens to run.

A data directory written by 4.4 is refused by 7.0 (`featureCompatibilityVersion`). Take a logical backup and create a **fresh volume**, keeping the old one, rather than attempting a sequential 4.4→5→6→7 upgrade. This was only possible because the 4.4 instance held no application data — verify that before discarding anything.

## Five `make` deploy and VM targets are stale or broken (ADR 0011)

- `deploy-staging` calls `gh workflow run deploy.yml --ref dev-deploy --field environment=staging`. The branch `dev-deploy` does not exist (verified: HTTP 404) and `deploy.yml` has no `environment` input — its inputs are `confirmation`, `service`, `digest`, and `confirmation` is required and never passed. The job is gated by `if: inputs.confirmation == 'PROMOTE staging'`, so it would be skipped even if the dispatch succeeded.
- `deploy-production` passes the same non-existent `environment` input, and `deploy.yml` implements staging only. There is no production dispatch path in that workflow.
- `status`, `backup-test` and `vault-unseal` cannot run: see Known defects in `AGENTS.md`.

Dispatch the workflow with `confirmation="PROMOTE staging"` instead of relying on these targets, and fix the targets before documenting them as usable.

## A presigned URL signs the host and the whole path, so the edge must not tidy it (ADR 0011)

An S3 presigned URL covers `scheme://host:port` and every byte of the object key. A browser given `https://<app>/bucket/key?...` only works if nginx forwards that path **unchanged** and passes the original `Host` (port included). A `rewrite` that strips the bucket prefix, or `proxy_set_header Host $proxy_host`, produces `SignatureDoesNotMatch` on every request while the container itself stays perfectly healthy — the failure looks like a credential bug and is not one.

That is why the object store publishes **no host port**: the route lives in the edge (`/<bucket>/` in `api.conf`, `web.conf` and the address-literal listener), with `$http_host` and no rewrite. Same-origin also means the browser sends no CORS preflight, so a signature problem is the only remaining class of failure there.

When an operator needs a different public origin — the VM address instead of the domain, another port — the fix is the `public_url` key of `kes-academy/<env>/rustfs`, not a Git change: the vault-agent template uses it with a default.

The second trap is in the same family: `X-Frame-Options: DENY` at the `http` level blanks the in-application document preview, which is an `<iframe>` of the signed URL. The bucket location re-declares `SAMEORIGIN`, because nginx `add_header` at a lower level **replaces** inherited headers rather than adding to them — so that location must repeat the other two security headers too.

## An object volume is not in the backup run (ADR 0011)

`deploy/backup.sh` archives a logical Postgres dump and `$BASE/secrets`. A named volume holding uploaded objects is neither: it is not dumped and it is not readable by the deploy account without root. Registering a document row and its bytes therefore have different durability. Before treating object storage as authoritative, add an explicit archive path for the volume (or an S3-to-S3 replication) and test a restore — the same rule as the databases outside IaC above.

## A memory cap reads as an application bug (ADR 0011)

The VM has no spare RAM: 7.8 Go, already 923 Mi of swap in use. A container that grows unbounded does not fail alone — it pushes the whole stack into swapping, and the symptom appears in whichever service answers a request slowly. Exit code 137 with no application traceback is the kernel, not the code. Measure before naming a number: `docker stats --no-stream` in a loop, because cAdvisor and node_exporter are not scraped here (`observability/prometheus.yml` reads prometheus, the collector and the services only), so there is no memory history to query.

Two caps silently break a service rather than protecting it, because the process sizes its own cache from the **host**, not from the container limit: redis with `--maxmemory 256mb` gets OOM-killed before `allkeys-lru` can evict anything under a 128m cap, and WiredTiger defaults mongo to roughly half of (host RAM − 1 Go), about 3.5 Go here. Set the cache under the cap (`--wiredTigerCacheSizeGB`) instead of raising the cap to the cache. `tests/render` holds both rules and the sum of the resident caps.

## Shared-infrastructure writes need explicit authorization (ADR 0011)

Writing to Vault, re-rendering the run directory, recreating the CI container, pruning a shared tmp directory or pushing to a shared clone are writes on infrastructure other people use. Each needs authorization for its own scope; a previous approval does not carry over.

A verification command must not write. `git pull`, an apply, a login that stores a credential and a container recreate are all writes — separate them from the check and ask. Back up a VM file before editing it and name the backup in the report. An accidental write during a check is reported, not hidden.
