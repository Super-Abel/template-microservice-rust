# KES Academy infra

Platform runtime only. No service domain, no web UI. Business code stays in the backend repository, the Next.js application in the web repository. Decision: ADR 0011 in the backend repository.

This repository renders compose files from a service catalog, pins image digests, bootstraps the VM with Ansible and drives deploys. It never builds an application image.

## Always

1. Identifiers are English, American spelling. French is limited to prose a person reads.
2. No secret, host address, SSH user or private key in Git. Vault or a git-ignored file.
3. Do not name any other product, repository or platform. Cite ADR 0011.
4. Image tags `dev`, `staging` and `prod` point at a digest already built. This repository does not rebuild the image.
5. Do not merge a pull request without review.

## Commands

Run from the repository root. `ENV` defaults to `staging`; every `make` target exports `ANSIBLE_CONFIG` from this directory.

| Command | Purpose |
|---|---|
| `make help` | List the documented targets |
| `make deps` | Install the Ansible collections into `.ansible/collections` |
| `make lint` | yamllint, ansible-lint, shellcheck, `py_compile`, render both envs, `compose config -q` on all four rendered files |
| `make test` | pytest on `tests/render/` (render unit tests) |
| `make render-staging` | Render staging into `out/staging/run/` |
| `make render-production` | Render production into `out/production/run/` |
| `make bootstrap-check` | Ansible dry-run of the VM provision (`--check --diff`) |
| `make bootstrap` | Provision the VM once (docker, vault, users, firewall, fail2ban, auditd, backup) |
| `make runner` | Register the GitHub Actions runner on the VM (prompts for a registration token) |
| `make deploy-staging` | Intended to trigger `deploy.yml` for staging — **currently broken, see Known defects** |
| `make deploy-production` | Intended to trigger `deploy.yml` for production — **currently broken, see Known defects** |
| `make status` | Print Vault initialized/sealed on the VM — **currently broken, see Known defects** |
| `make backup-test` | Run `deploy/backup.sh` manually on the VM — **currently broken, see Known defects** |
| `make vault-secret ENV= KV= KEY=` | Merge one key into Vault KV path `KV` (masked prompt, or `PLAIN=`) |
| `make vault-unseal` | Unseal Vault with three Shamir keys — **currently broken, see Known defects** |

Direct scripts, used by CI and by the deploy account on the VM:

| Command | Purpose |
|---|---|
| `python3 deploy/render.py <env> <dest> [--base DIR] [--uid N] [--gid N]` | Build `<dest>/platform/` and `<dest>/apps/` from `envs/<env>.yml`, `services.yml`, `versions/images.yml`, `compose/`. Reads no secret |
| `python3 deploy/promote.py <service> <repo:tag@sha256:<hex>> <staging\|production>` | Pin one application digest in `versions/images.yml`, in place, comments and ordering preserved |
| `deploy/deploy.sh <staging\|production>` | On the VM: render → Vault init/reconcile → platform up → apps-core → apps-extended → HTTPS smoke → object-store round-trip → prune |
| `deploy/backup.sh <staging\|production>` | borgbackup run; installed as a systemd timer by `make bootstrap` |
| `python3 deploy/object_storage_probe.py --env-file <rendered .env> [--pin ADDR] [--cacert FILE]` | Sign one PUT/GET with the credentials vault-agent rendered, send them to the public endpoint through the edge, read the bytes back. Prints a verdict, never a credential |
| `python3 deploy/vault.py <command> --base /opt/kes-academy` | On the VM: `bootstrap`, `secrets`, `postgres`, `auth`, `ghcr`, `kv-patch`, `unseal`, `status`, `credential` |
| `bash .github/jenkins-build.sh <target> [service] [digest]` | Queue the Jenkins infra job and wait for its result (used by every workflow) |

## CI

GitHub Actions do not run the quality gates; they queue Jenkins on the `kes-ci` self-hosted runner.

| Workflow | Trigger | Jenkins call |
|---|---|---|
| `ci.yml` | `pull_request`, push on `main` | `jenkins-build.sh none` |
| `deploy.yml` | `workflow_dispatch`, gated by `if: inputs.confirmation == 'PROMOTE staging'` | `jenkins-build.sh staging <service> <digest>` |
| `promote.yml` | `workflow_dispatch` (`service`, `digest`, `target_env`) | none — edits `versions/images.yml` and pushes with `INFRA_BUMP_TOKEN` |

## Prerequisites

Python 3 with `jinja2` and `pyyaml`; `ansible-core`, `ansible-lint`, `yamllint`, `shellcheck`; Docker Compose v2 (`docker compose`); `gh` for the deploy targets; `ssh` with `DEPLOY_SSH_PRIVATE_KEY_FILE` exported for the VM targets. Ansible collections come from `ansible/requirements.yml` (`community.general >=10.0.0`, `ansible.posix >=1.6.0`) — run `make deps` after a clean checkout. `age` is pinned with a checksum in `versions/packages.yml`; the Docker and OS package versions are pinned per distribution there too.

On a Windows workstation `yamllint`, `ansible-lint`, `shellcheck` and `ansible-playbook` are normally absent, so `make lint`, `make bootstrap-check` and `make bootstrap` do not run there. Locally runnable: `make test`, `make render-staging`, `make render-production`. The full lint gate runs on Jenkins (`ci.yml`), which is the authority.

## Map

- `services.yml` — service catalog: port, public prefix, rewrite, profile (`core`/`extended`/`web`), health path, migrate flag, platform needs, replicas, `internal_only`. Source of truth for `render.py` and CI
- `versions/images.yml` — platform digests plus per-environment application digests
- `versions/packages.yml` — pinned OS packages per distribution, `age` version and checksums
- `envs/staging.yml`, `envs/production.yml` — environment descriptors, no secret values
- `compose/platform/platform.yml.j2`, `compose/apps/apps.yml.j2` — Jinja2 templates that `render.py` expands
- `ansible/` — `bootstrap.yml`, `runner.yml`, `group_vars/all.yml`, `roles/` (base, docker, vault, users, firewall, fail2ban, auditd, backup, github_runner), `inventories/<env>/hosts.yml`
- `deploy/` — `render.py`, `promote.py`, `vault.py`, `deploy.sh`, `backup.sh`, `object_storage_probe.py`
- `tests/render/` — pytest for the renderer
- `docs/pitfalls.md` — operational traps already paid for, each attached to an ADR
- `out/` — rendered output and lint artifacts, git-ignored

## Invariants

1. `render.py` rejects an image without a digest and any `latest` tag. A pinned digest is the only accepted reference.
2. A service with no pinned digest for the target environment is skipped, not rendered as an empty upstream. Keeping `services.yml` honest is preferable to rendering a stub.
3. Application digests in `versions/images.yml` are written by `promote.py` (or the promote workflow), never edited by hand.
4. `authz` is `internal_only`: no public nginx route and no smoke target (ADR 0013). Do not add a `prefix` to it.
5. `ansible/inventories/<env>/hosts.yml` is committed; `hosts.local.yml` and `admin-cidrs.yml` are git-ignored operator overrides.
6. Local `make up` stays in the backend `deploy/compose` directory until this repository owns the platform boot.
7. The deploy pipeline runs as the deploy account on the VM; host and account live in Jenkins credentials, not in this repository.
8. A platform data service publishes no host port. The object store is reached by name on the `kes-academy` network; a browser reaches it through nginx at the bucket path, because a presigned URL signs host:port and the whole key (`docs/pitfalls.md`).
9. The object-store credential pair lives once, at `kes-academy/<env>/rustfs`: the container boots with it and the services sign with it. `vault.py secrets` never regenerates a pair that exists — rotation orphans every stored URL.
10. Every rendered service carries a `mem_limit`: the host has no spare RAM, so an uncapped process turns its own growth into swapping for everything else. `tests/render` fails on an uncapped service and on a resident sum above the budget. Where a cap would fall below a service's own cache setting, lower the cache in its `command` instead (redis, mongo).

## Known defects

Five targets cannot run.

- `Makefile:66` (`make deploy-staging`) — dispatches `--ref dev-deploy`, a branch that does not exist (verified: HTTP 404), and passes `--field environment=staging`, which is not an input of `deploy.yml`. Its inputs are `confirmation`, `service`, `digest`; `confirmation` is required and never passed, and the job is gated by `if: inputs.confirmation == 'PROMOTE staging'`.
- `Makefile:69` (`make deploy-production`) — passes the same non-existent `environment` input, and `deploy.yml` implements staging only. There is no production dispatch path in that workflow.
- `Makefile:90` (`make vault-unseal`) — the host argument is the literal string `$(shell ...)`. The command reaches ssh with a placeholder.
- `Makefile:97` (`make backup-test`) and `Makefile:103` (`make status`) — `$(HOST)` is never defined in this file, so ssh is invoked as `ssh -i "" ""`. Verified: `make status` fails with `connect to host  port 22: Connection refused`.

Fix the ssh targets by reusing the inventory lookup that `vault-secret` uses (`Makefile:82`), or by defining `HOST` from the inventory once. Fix the dispatch targets by passing `confirmation` and dropping `environment`, and decide whether production gets its own workflow.
