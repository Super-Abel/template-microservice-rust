# Service d'exemple

Un service tient en cinq paquets : `domain`, `application`, `infrastructure`, `api` et la
racine de composition. Chacun porte le nom du service (`svc-template-domain`, `svc-template`,
…), tandis que les clés de dépendance gardent le nom de la couche : le code s'écrit
`use domain::Sample;` même quand plusieurs services coexistent dans le workspace.

## Couches

| Dossier | Contenu | Interdit |
|---|---|---|
| `crates/domain` | entités, invariants, événements d'état | Axum, Tokio net, SQLx, serde, toute couche |
| `crates/application` | cas d'usage et ports (`SampleUnitOfWork`, `OutboxStore`, `Publisher`) | un adaptateur, un framework HTTP, un driver |
| `crates/infrastructure` | adaptateurs (mémoire, Postgres, lapin, Redis, settings) | dépendre de `api` |
| `crates/api` | routes, corps de requête, mapping des erreurs, santé | dépendre de `infrastructure` |
| `src/` | la couture : `composition.rs`, `manifest.rs`, deux binaires | la logique métier |

`tests/layering.rs` relit chaque `Cargo.toml` et refuse l'édition de manifest qui autoriserait
un `use` entre couches impossibles. Le compilateur refuse déjà l'`use` lui-même.

## La couture

`src/composition.rs` est le seul module qui voit un adaptateur et le transport en même temps.

- `build(&settings)` ouvre la porte (`validates_runtime`, puis les dépendances dures), choisit
  le magasin, et rend un `Router`. Changer d'adaptateur est une ligne ici, jamais dans un cas
  d'usage.
- `migrate(settings)` applique `kit_db::MIGRATION_0001` puis la migration du service.
- `outbox(settings)` et `relay_forever(store, publisher)` alimentent le binaire
  `svc-template-worker` : revend le lot, publie, attend la confirmation, puis date la ligne.
- `init_tracing` rend du texte en développement et du JSON ailleurs.

Chaque variable d'environnement porte le préfixe `KIT_` et se lit dans un seul endroit,
`crates/infrastructure/src/settings.rs`. `assert_runtime` répond par une phrase, pas par un
panic : `KIT_APP_ENV` inconnu, secret de développement hors développement, secret de moins de
32 octets, secret de curseur encore celui du gabarit. `make run` fonctionne sans conteneur
grâce à `memory://` ; `migrate` et le relais le refusent.

## Santé

`/health` répond toujours, `/health/ready` rend 503 si une sonde échoue (750 ms maximum par
sonde, Postgres, RabbitMQ, Redis), `/health/ports` compare les dépendances déclarées par
`config.yaml` et `src/manifest.rs` à celles que `KIT_SERVICES_ACTIFS` a trouvées au
démarrage. Les sondes arrivent en closures : `api` ne nomme aucun driver.

## Ajouter une feature

1. Écrire l'invariant dans `crates/domain` : un type, ses transitions explicites, ses erreurs
   `kit_core::DomainError`.
2. Déclarer le besoin du cas d'usage dans `crates/application/src/ports.rs` (une méthode de
   plus sur le port).
3. Écrire le cas d'usage dans `crates/application/src`, tester avec le fake de
   `src/tests/fake.rs`. Le port d'écriture prend l'entité, l'événement et la réponse stockée :
   un cas d'usage ne peut pas publier plus tard.
4. Implémenter le port dans `crates/infrastructure` (mémoire d'abord, SQL ensuite).
5. Exposer la route dans `crates/api` : `state.store.open()` par requête, corps haché avant
   d'être lu, erreur mappée en RFC 9457. Le handler ne choisit jamais un adaptateur.
6. Câbler l'adaptateur dans `src/composition.rs`, déclarer la dépendance dans `manifest.rs`
   et `config.yaml`, et écrire le test HTTP du parcours dans `tests/`.

## Le cycle REST de `Sample`

| Verbe | Répond | Notes |
|---|---|---|
| `POST /template/samples` | 201 + `Location` + `ETag` | `Idempotency-Key` obligatoire, le rejeu rend la réponse stockée |
| `GET /template/samples` | 200 + page + `next_cursor` | keyset sur l'UUIDv7, curseur signé HMAC, `limit` hors 1..100 → 400 |
| `GET /template/samples/{id}` | 200 + `ETag` | l'`ETag` est la version de l'agrégat |
| `PATCH /template/samples/{id}` | 200 + nouvel `ETag` | `If-Match` obligatoire : absent 428, illisible 400, périmé 409 |
| `DELETE /template/samples/{id}` | 204 sans corps | `If-Match` obligatoire, la ligne part seulement si elle porte encore cette version |

La version est contrôlée deux fois : l'agrégat refuse un appelant périmé avant d'écrire, et
le prédicat `WHERE version = …` ferme la fenêtre entre cette lecture et l'écriture. Les
octets du curseur sont les mêmes que ceux du squelette Python — `kit_web` le prouve.

## Gardes

| Fichier | Ce qu'il empêche |
|---|---|
| `tests/layering.rs` | un étage qui en voit un autre, un driver hors `infrastructure` |
| `tests/migrations.rs` | redéfinir `inbox`, `idempotency_key` ou `outbox`, oublier `IF NOT EXISTS` |
| `tests/manifest.rs` | un `config.yaml` qui ne raconte pas la même chose que le code |
| `tests/routes.rs` | une frontière HTTP silencieuse : 401, 403, 400, 409, rejeu, santé |
| `tests/composition.rs` | un démarrage que la porte aurait dû refuser |

`make coverage` tient `domain` et `application` à 90 % de branches ou plus.

## Supprimer cet exemple

`Sample` sert à montrer la forme : `crates/domain/src/samples.rs`,
`crates/application/src/samples.rs`, `crates/infrastructure/src/memory.rs`,
`crates/api/src/routes.rs` et le `tests/` de la racine. Remplacez-les par votre agrégat,
gardez la structure des crates.
