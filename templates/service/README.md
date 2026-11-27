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
| `crates/api` | les deux adaptateurs entrants (`routes` pour les verbes, `graphql` pour un document), corps de requête, mapping des erreurs, santé | dépendre de `infrastructure` |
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

`/health/live` répond toujours, `/health/ready` rend 503 si une sonde échoue (750 ms maximum par
sonde, Postgres, RabbitMQ, Redis), `/health/ports` compare les dépendances déclarées par
`config.yaml` et `src/manifest.rs` à celles que `KIT_SERVICES_ACTIFS` a trouvées au
démarrage. Les sondes arrivent en closures : `api` ne nomme aucun driver.

La passerelle ne publie que la vivance, et avec `location =` : un préfixe transmettrait aussi
`/health/ready` et `/health/ports`, qui décrivent les dépendances d'un service à un client sans
jeton. `scripts/smoke.sh` le vérifie en regardant quel chemin l'amont reçoit.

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
   d'être lu, erreur mappée en RFC 9457. Le handler ne choisit jamais un adaptateur. Si la
   feature se lit aussi en document, ajoutez le champ dans `graphql.rs` — il appelle le même cas
   d'usage et mappe la même erreur par `refusal`.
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

## La porte GraphQL sur le même cycle

`POST /graphql` est le second adaptateur entrant. Il appelle les mêmes cas d'usage, lit la même
politique de page dans `crates/api/src/contract.rs` et vérifie le même jeton dans `auth.rs` ; il
n'ajoute aucune règle. `GET /graphql` ne rend jamais le résultat d'un document : la console de
développement, ou un 404 `application/problem+json` comme toute route masquée.

| REST | GraphQL | Ce qui change de porte |
|---|---|---|
| `POST /template/samples` + `Idempotency-Key` | `mutation { createSample(name: "x") { id } }` + le même en-tête | la clé reste un en-tête ; le rejeu vit dans le cas d'usage, les deux portes l'héritent |
| `GET /template/samples?limit=&cursor=` | `samples(limit:, cursor:) { items { … } nextCursor }` | une page, pas d'en-tête ; `limit` hors 1..100 refuse des deux côtés |
| `GET /template/samples/{id}` + `ETag` | `sample(id:) { id name status version }` | la version devient un champ : un client document ne lit pas un en-tête |
| `PATCH` + `If-Match` | `updateSample(id:, name:, ifMatch:)` | pas de 428 : `ifMatch` est non-null, un document qui l'omet est refusé comme mauvais document |
| `DELETE` → 204 sans corps | `deleteSample(id:, ifMatch:)` → `true` | un document a toujours un corps, l'absence devient une valeur |
| 409 `urn:kit:error:version-conflict` | `errors[0].extensions = { code: "version-conflict", status: 409 }` | un refus, deux enveloppes, même message |

Deux bornes viennent du démarrage et un document ne les déplace pas : `KIT_GRAPHQL_MAX_DEPTH` (5)
et `KIT_GRAPHQL_MAX_COMPLEXITY` (200). L'`Schema` est compilé une fois dans
`composition::graph(settings)` et partagé par `Arc`. L'identité du demandeur se résout avant le
document, donc un mauvais jeton répond 401 en RFC 9457 ici aussi. `docs/adr-0005-rest-and-graphql-cohabit.md`
dit pourquoi le masquage des erreurs se fait à la frontière de réponse et pourquoi la largeur se
borne en complexité plutôt qu'en alias.

## Gardes

| Fichier | Ce qu'il empêche |
|---|---|
| `tests/layering.rs` | un étage qui en voit un autre, un driver hors `infrastructure`, un transport hors `api`, une des deux portes absente de `api` |
| `tests/migrations.rs` | redéfinir `inbox`, `idempotency_key` ou `outbox`, oublier `IF NOT EXISTS` |
| `tests/manifest.rs` | un `config.yaml` qui ne raconte pas la même chose que le code |
| `tests/routes.rs` | une frontière HTTP silencieuse : 401, 403, 400, 409, rejeu, santé, et la dérive entre les deux portes |
| `tests/composition.rs` | un démarrage que la porte aurait dû refuser |
| `crates/api/src/ide.rs` | une asset de la console non épinglée ou sans `integrity` |

`make coverage` tient `domain` et `application` à 90 % de branches ou plus.

## Supprimer cet exemple

`Sample` sert à montrer la forme : `crates/domain/src/samples.rs`,
`crates/application/src/samples.rs`, `crates/infrastructure/src/memory.rs`,
`crates/api/src/routes.rs`, `crates/api/src/graphql.rs` et le `tests/` de la racine.
Remplacez-les par votre agrégat, gardez la structure des crates.
