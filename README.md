# Backend template Rust

Même forme que le template Python : un workspace, une bibliothèque partagée, un service hexagonal d'exemple, et une commande pour en copier un autre.

Les bibliothèques partagées sont `kit-core`, `kit-db` (unité de travail, inbox, idempotence, SQL de migration), `kit-messaging` (outbox et relay), `kit-security` (JWT HS256), `kit-authz` (permissions), `kit-events` (catalogue), `kit-observability`, `kit-storage`, `kit-testing` et `kit-web`.

## Architecture

Le service d'exemple est éclaté en un crate par couche, et c'est Cargo qui tient le sens des dépendances :

| Crate | Paquet | Ce qu'il voit |
|---|---|---|
| `templates/service/crates/domain` | `svc-template-domain` | `kit-core` seulement |
| `templates/service/crates/application` | `svc-template-application` | `domain` |
| `templates/service/crates/infrastructure` | `svc-template-infrastructure` | `domain`, `application` |
| `templates/service/crates/api` | `svc-template-api` | `domain`, `application` — les deux adaptateurs entrants, `routes` et `graphql` |
| `templates/service` | `svc-template` (bins `svc-template`, `svc-template-worker`) | les quatre : la couture de composition |

Les clés de dépendance gardent le nom de la couche (`domain = { path = "../domain", package = "svc-template-domain" }`), donc le code se lit `use domain::Sample;` même quand deux services coexistent dans le workspace. `templates/service/tests/layering.rs` refuse un `Cargo.toml` qui accorderait plus.

`templates/service/migrations` contient le SQL. `svc-template-worker` confirme les événements de l'outbox. `make up` lance le coffre, Postgres, RabbitMQ, Redis, l'API, le worker et la passerelle. `.pre-commit-config.yaml` et `.gitleaks.toml` couvrent les hooks et le scan de secrets.

## Démarrer

```bash
cargo test --workspace
cargo run -p svc-template
make new-service NAME=billing
```

`make up` lance Postgres, l'API et la passerelle sur http://127.0.0.1:8080 (`/api/template/samples`, et `/graphql` pour le document). La pile applique les migrations, puis l'API écrit dans Postgres. `cargo run -p svc-template` seul garde les échantillons en mémoire.

## Nouveau service

`make new-service NAME=billing` copie `templates/service` vers `services/billing`, renomme les cinq paquets (`billing`, `billing-domain`, `billing-application`, `billing-infrastructure`, `billing-api`), ajoute `COPY services/billing` au `Dockerfile` et déclare `services/billing` dans `members` du `Cargo.toml` racine. Le nom doit être en minuscules, chiffres et tirets.

## Commandes

| Commande | Rôle |
|---|---|
| `make check` | lint, tests et fumée : tout ce qu'un commit doit passer |
| `make lint` | `cargo fmt --check` et clippy `-D warnings` |
| `make test` | `cargo test --workspace` |
| `make coverage` | Porte de couverture (branche ≥ 90 %) sur `domain` + `application` |
| `make smoke` | Boot du binaire et les deux portes sur une vraie socket |
| `make run` | L'exemple sur 8080 |
| `make migrate` / `make worker` | DDL, puis le relais d'outbox |
| `make hooks` / `make secrets` | Hooks Git, scan gitleaks |
| `make up` / `make down` | Coffre, Postgres, RabbitMQ, Redis, API, worker et passerelle |

`make test` appelle le routeur en process : il ne voit ni un binaire qui refuse de démarrer, ni une variable d'environnement que personne ne lit, ni une en-tête de réponse qu'un client reçoit vraiment. `scripts/smoke.sh` comble ce trou. Il construit, lance `svc-template.exe` sur 18099, fabrique son propre HS256 avec openssl, et promène le cycle complet d'une ligne — écrite en REST, lue en GraphQL, reprise au cursor près — avant de redémarrer le process trois fois pour prouver que `KIT_GRAPHQL_MAX_DEPTH`, `KIT_GRAPHQL_MAX_COMPLEXITY` et le secret de gabarit sont lus par le binaire, et non par le test. Quand Docker répond, la passerelle est jouée pour de vrai : `deploy/compose/nginx.conf` boot dans un conteneur derrière un amont qui renvoie le chemin reçu, ce qui prouve le `nginx -t` par le même mouvement et montre quels chemins sortent réellement du conteneur — le fichier seul ne le dit pas.

Un corps qui n'est pas un document JSON se refuse de la même façon des deux côtés : `api/src/body.rs` lit les octets sous un plafond de 2 Mio et répond `urn:kit:error:body-invalid` (400), ou `urn:kit:error:body-too-large` (413), en `application/problem+json` — là où `Bytes` laissait axum rendre son 413 en `text/plain`. Le squelette Python applique le même plafond et les mêmes urn (`kit_web/body.py`), et `scripts/smoke.sh` joue les trois refus sur une vraie socket.

## Licence

MIT, voir `LICENSE`. Le dépôt se copie avec ses portes : `make check` tient format, clippy, tests et fumée, `make hooks` installe les crochets, `make secrets` cherche ce qui n'aurait jamais dû être committé. Un secret lu à l'environnement y reste, la porte de démarrage le vérifie.
