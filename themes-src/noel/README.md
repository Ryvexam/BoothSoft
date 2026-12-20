# Thème « Noël » : sources des visuels

Les images brutes (branche `claude/noel-raw-assets`, commit `fdb574c`, dossier `themes-src/noel/raw/`, à récupérer dans `themes-src/noel/raw/` pour refaire les assets) sont celles générées par la CLI Codex (génération d'images
intégrée, codex-cli 0.177.4), sur fond vert uni pour le logo et les cadres, puisqu'un
générateur ne sait pas dessiner la transparence.

`themes/noel/assets/` en est tiré par :

```sh
python3 scripts/theme-art/key_green.py themes-src/noel/raw themes/noel/assets
```

(détourage du vert avec un bord doux et retrait du reflet vert, logo recadré,
cadres agrandis à 1800×1200 et 1200×1800, fond ramené à 1600×1000).
