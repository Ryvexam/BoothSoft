# Boutique en ligne : les commandes arrivent dans le planning

> Statut : livré en 0.34.0 (28/12/2026). Code : `src/shop_orders.rs`, `src/kiosk/admin/shop.rs`.

Un exploitant qui vend ses locations sur **WooCommerce, PrestaShop ou Shopify** retrouve
les commandes payées dans le planning de la borne. Rien à installer sur la boutique : la
borne lit les commandes par l'API de la boutique, avec une clé en **lecture seule**.

1. Maintenance › Système › Site & boutique › **Boutique en ligne** : plateforme, adresse, clé, puis
   **Tester** (lit les commandes sans toucher au planning).
2. Maintenance › Événements › Planning › **Récupérer les commandes**, à la main, quand la borne a Internet.

## Préparer le produit

Le client doit donner la date de son événement en commandant. Un champ texte ou date suffit,
sur le produit ou sur la page de commande :

| Ce que la borne cherche | Noms de champ reconnus (majuscules et accents sans importance) |
| --- | --- |
| **Date** (obligatoire) | Date de l'événement, Date de la prestation, Date de location, Date de réservation, Date de début, Date du mariage, Event date, Rental date, Booking date, Start date, Date. Un autre nom se règle dans « Champ de la date ». |
| Dernier jour | Date de fin, Date de retour, Dernier jour, End date, Return date |
| Nom | Nom de l'événement, Event name. Sinon le nom du client (WooCommerce), sinon « Commande 1042 » |
| Tirages | Champ « Tirages » ou « Nombre de tirages », ou « 200 tirages » écrit dans le produit, la déclinaison ou une option ; multiplié par la quantité |
| Livre d'or vidéo | « Livre d'or vidéo » dans un produit ou une option (un livre d'or papier est ignoré) |

Dates lues : `2027-06-12`, `12/06/2027`, `12 juin 2027`, `June 12, 2027`, « du 12/06/2027 au
14/06/2027 ». Le **jour vient en premier**, sauf si le nom du champ contient `MM/DD`. Une
date illisible (« cet été », année sur deux chiffres) est signalée avec le numéro de la commande.

Une option vendue sur une ligne à part (« +100 tirages ») rejoint la location quand la
commande n'en contient qu'une. « Produits de location » limite la lecture à certaines
références (SKU) : utile si la boutique vend autre chose avec une date, ou pour réserver
un produit à chaque borne.

## Brancher la boutique

### WooCommerce

- WooCommerce › Réglages › Avancé › **API REST** › Ajouter une clé, droit **Lecture**.
  Recopier la clé client (`ck_…`) et le secret (`cs_…`).
- Réglages › Permaliens : tout sauf « Simple » (sinon l'API répond 404).
- Commandes lues : « En cours » et « Terminée ».

### PrestaShop (vérifié avec 8.2)

- Paramètres avancés › **Webservice** : l'activer, ajouter une clé, cocher **Afficher (GET)**
  pour `orders`, `customizations` et `product_customization_fields`, rien d'autre.
- La date est un champ de **personnalisation** du produit (type texte).
- Commandes lues : celles que PrestaShop compte comme valides (paiement accepté, non annulées).

### Shopify

- [Dev Dashboard](https://shopify.dev/docs/apps/build/authentication-authorization/access-tokens/client-credentials-grant) :
  créer une application dans la **même organisation** que la boutique, avec les droits
  `read_orders` **et** `read_all_orders`, puis l'installer sur la boutique.
- Settings › Access requests › **Protected customer data access** : demander l'accès (accordé
  tout de suite aux applications personnelles).
- Recopier l'identifiant et le secret client. Adresse : celle qui finit par `.myshopify.com`.
  Le jeton d'une ancienne application (`shpat_…`) marche aussi, seul dans « Secret client ».
- La date est une propriété de ligne du produit (champ du thème) ou un attribut du panier.
- Commandes lues : payées, payées en partie (acompte) ou remboursées en partie.
- Sans `read_all_orders`, Shopify cache sans le dire les commandes de plus de 60 jours : la
  borne refuse alors de lire, pour ne pas retirer de vrais événements.

## Règles

- Commandes des **deux dernières années** ; seuls les événements à venir ou en cours sont ajoutés.
- Référence de l'événement : `WOO-…`, `PRESTA-…` ou `SHOPIFY-…` + numéro de commande (`-2`
  pour une autre ligne de la même commande). Une deuxième lecture met à jour, ne double pas.
- Un nom ou un quota changé sur la borne est gardé, comme pour le site (`EVENT_FRAMES.md` § 13).
- Commande annulée ou remboursée : l'événement est retiré s'il n'a pas commencé. La boutique
  et le site de l'exploitant ne touchent jamais aux événements l'un de l'autre.
- **Tout ou rien** : une page illisible, un droit manquant ou trop de commandes arrêtent la
  lecture et le planning ne bouge pas.
- Deux locations du même nom : la deuxième porte son numéro de commande (quota et dossier à part).

## Sécurité

- La clé est dans `BoothSoft/shop-key` (droits 0600 sous Unix), jamais réaffichée, et liée à
  une plateforme et une adresse : changer l'adresse ne l'envoie pas ailleurs. Elle voyage dans
  un en-tête, jamais dans l'adresse. HTTPS obligatoire, redirections refusées.
- Une clé de lecture donne accès aux commandes, donc aux **coordonnées des clients** : la
  borne ne garde que nom, dates et options, mais en cas de vol du PC, supprimer la clé dans la boutique.

## Limites

- Pas de cadre par événement : la boutique n'en fournit pas, celui de la borne sert.
- L'envoi des photos après l'événement reste vers le site de l'exploitant (`GALLERY_UPLOAD.md`).
- Une boutique ne sait pas quelle borne part où : avec plusieurs bornes, un produit (SKU) par borne.
- Les extensions de réservation qui gardent la date hors des champs de la commande ne sont pas lues.

## Vérifié / non vérifié

Vérifié sous Linux contre de vraies boutiques locales : WooCommerce 11.4.1 (124 commandes, 2
pages) et PrestaShop 8.2.1 (114 commandes, 2 pages) : dates, tirages, livre d'or, commandes annulées, impayées ou
illisibles. **Shopify : seulement contre une fausse API** écrite d'après sa documentation
(version 2026-10), pas une vraie boutique. Non vérifié : Windows, extensions de champs du commerce.

Refaire l'essai : `BS_SHOP=woocommerce BS_SHOP_URL=… BS_SHOP_ID=… BS_SHOP_SECRET=… cargo test --lib live_shop -- --ignored --nocapture`.
