# ADR 0011 — Third repository: platform runtime

**Status:** accepted
**Date:** 2026-10-23
**Decider:** KES I&P team
**Amends:** ADR 0001

## Context

The backend and the web are already two repositories (ADR 0001).
The local platform (`make up`) lives in `kes-academy-backend/deploy/compose` so Sprint 0 can boot M1 and M8 next to the code.

Staging and production need a place for image digests, environment layout, the shared data stores, the proxy, backups and secret delivery.
That place is not the service code and not the Next.js application.
The hosting target (Q-P4-1) is still open. Kubernetes stays out of V1.

## Decision

Three repositories:

- `kes-academy-backend` — services, libraries, Dockerfiles, OpenAPI and AsyncAPI. Local Compose stays here through Sprint 0.
- `kes-academy-web` — Next.js application and the generated API client.
- `kes-academy-infra` — platform runtime: environment descriptors, promoted image digests, proxy, data stores, Vault delivery, backup and restore, observability. No business feature, no OpenAPI.

`kes-academy-infra` contains no host address, no SSH user, no private key and no secret value.
Those stay in Vault or in git-ignored files.

A playbook or a production Compose file is added when KES confirms the host.
Until then the repository holds the boundary and empty environment slots, not a fake server.

`kes-academy-mobile` remains the Sprint 12 repository. It is not part of this decision.

## Consequences

- Promoting an image is a change in `kes-academy-infra` (a digest), not a rebuild inside the backend.
- A developer still runs `make up` from the backend.
- Filling `envs/staging.yml` and `envs/production.yml` waits for Q-P4-1.
- Splitting a module out of a service stays ADR 0010. This repository does not create services.
