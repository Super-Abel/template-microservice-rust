# Service d'exemple

Un service tient en cinq crates : `domain`, `application`, `infrastructure`, `api` et le binaire de composition à la racine. Chaque paquet porte le nom du service (`svc-template-domain`, `svc-template`, …), tandis que les clés de dépendance gardent le nom de la couche : le code s'écrit `use domain::Sample;` même quand plusieurs services coexistent dans le workspace.

## Couches

| Dossier | Contenu | Interdit |
|---|---|---|
| `crates/domain` | entités, invariants, événements d'état | Axum, Tokio net, SQLx, serde, toute couche |
| `crates/application` | cas d'usage et ports (`SampleUnitOfWork`) | un adaptateur, un framework HTTP |
| `crates/infrastructure` | adaptateurs du port (mémoire, puis Postgres) | dépendre de `api` |
| `crates/api` | routes, corps de requête, mapping des erreurs | dépendre de `infrastructure` |
| `src/` | racine de composition : câblage, port, démarrage | la logique métier |

`tests/layering.rs` vérifie ce graphe en lisant les `Cargo.toml`. Un `use` entre couches impossibles ne compile déjà pas : la porte attrape l'édition de manifest qui la permettrait.

## Ajouter une feature

1. Écrire l'invariant dans `crates/domain` : un type, ses transitions explicites, ses erreurs `kit_core::DomainError`.
2. Déclarer le besoin du cas d'usage dans `crates/application/src/ports.rs` (une méthode de plus sur le port).
3. Écrire le cas d'usage dans `crates/application/src`, tester avec le fake de `src/tests/fake.rs`.
4. Implémenter le port dans `crates/infrastructure` (mémoire d'abord, SQL ensuite) : c'est le seul crate qui voit un driver.
5. Exposer la route dans `crates/api` et mapper l'erreur en RFC 9457. Le handler reçoit l'état, il ne choisit jamais un adaptateur.
6. Câbler l'adaptateur dans `src/main.rs`. Le test HTTP du parcours complet vit dans `tests/`.

## Supprimer cet exemple

`Sample` sert à montrer la forme : `crates/domain/src/samples.rs`, `crates/application/src/samples.rs`, `crates/infrastructure/src/memory.rs`, `crates/api/src/routes.rs` et le `tests/` de la racine. Remplacez-les par votre agrégat, gardez la structure des crates.
