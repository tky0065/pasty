# pasty

## Agent skills

Pipeline EnokFactory : `/enok` (orchestrateur) → grilling + docs du domaine → tickets → `gii` / `gii-frontier` → bilan.

### Issue tracker

Issues GitHub sur `tky0065/pasty`, via `gh`. See `docs/agents/issue-tracker.md`.

### Triage labels

Labels par défaut (needs-triage, needs-info, ready-for-agent, ready-for-human, wontfix), plus P0–P3 et frontend. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context : `GLOSSARY.md` + `docs/adr/` à la racine. See `docs/agents/domain.md`.

### EnokFactory

Autonomie `autopilot`, intégration `branch`, frontend `yes`. See `docs/agents/enokfactory.md`.

`gii` peut fusionner dans la branche principale après revue par un autre modèle et contrôles verts, sans force-push, puis supprimer la branche de l'issue.
