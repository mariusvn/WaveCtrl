# WaveCtrl : liste des features

Étude du 25 décembre 2026.

**But :** un radar de contrôle aérien libre et natif, pour DCS d'abord, où n'importe quel simulateur peut se brancher.

## Comment lire

**V** = version visée : **1** première version utilisable, **2** ensuite, **3** plus tard.

**Score** = importance sur 10 pour le but du projet, sans tenir compte du travail demandé. Dans chaque thème, les features sont triées par score.

| Score | Signification |
|---|---|
| 10 | Sans elle, le logiciel n'a pas de raison d'être |
| 8 à 9 | Essentielle, elle fait choisir ce logiciel |
| 6 à 7 | Importante, un contrôleur régulier l'attend |
| 4 à 5 | Utile, mais on peut s'en passer un moment |
| 1 à 3 | Confort, ou besoin rare |

Les scores sont mon jugement. J'ai regardé quatre choses : la qualité du radar au quotidien, l'utilité dans DCS, les demandes d'utilisateurs, et ce qui distingue le logiciel des autres.

**Origine** = où la feature existe déjà, ou qui la demande :

| Code | Signification |
|---|---|
| ES | EuroScope |
| PL | Plugins EuroScope (TopSky, Ground Radar, vSMR, RDF, AMAN…) |
| AU | Aurora (IVAO) |
| CRC | CRC et la suite vNAS (VATSIM USA) |
| VS | vatSys (VATSIM Australie) |
| LA | LotAtc |
| TR | TRACS |
| PRO | Systèmes et documents professionnels (Eurocontrol, FAA) |
| SIM | Simulateurs de contrôle (openScope, BlueSky, ATC-pie…) |
| **DEM** | Demandé ou reproché par des utilisateurs |
| **NEW** | Pas trouvé ailleurs pendant l'étude, ou proposition de ma part |

---

## Règle n° 1 : voir ce que verrait un vrai contrôleur

> **Si un radar de ton camp voit l'avion, il est affiché. Si aucun radar ne le voit, il n'est pas affiché, et ton ordinateur ne reçoit même pas sa position.**

Toutes les autres features passent après celle-ci. En cas de doute, une fonction qui révèle une information en trop est un bug.

### Ce que le contrôleur sait, selon la source

| Source | Position | Altitude | Identité | Type | Camp |
|---|---|---|---|---|---|
| Radar primaire 2D | Oui | Non | Non | Non | Non |
| Radar primaire 3D | Oui | Oui | Non | Non | Non |
| Transpondeur, mode 3/A | Oui | Non | Code seulement | Non | Non |
| Transpondeur, mode C en plus | Oui | Oui | Code seulement | Non | Non |
| IFF mode 4 valide | Oui | Selon le radar | Non | Non | **Ami** |
| Plan de vol corrélé au code | Oui | Selon le radar | Indicatif | Oui | Selon le plan |
| Déclaration d'un contrôleur | Inchangé | Inchangé | Choisi | Choisi | Choisi |

Un avion ennemi sans transpondeur est donc un simple écho **inconnu**. C'est au contrôleur de le déclarer hostile.

### Quand un radar voit une cible

| Condition | Qui répond |
|---|---|
| Le radar existe, il est en vie et allumé | DCS |
| La cible est dans sa portée et son volume de balayage | DCS, sinon notre modèle |
| Ni relief ni horizon entre les deux | DCS, sinon notre modèle |
| La cible est assez grosse et assez rapide | DCS, sinon notre modèle |
| L'antenne est passée dessus | Notre modèle |

### D'où vient la réponse
1. **Radars présents dans la mission** (sol, navires, AWACS) : on demande à DCS, radar par radar, avec la détection limitée au radar. DCS donne la dernière position connue et l'heure de détection.
2. **Radars d'aérodrome** : à ma connaissance, DCS ne les simule pas tous comme des unités. Le serveur les déclare et notre modèle calcule leur vue, avec le relief de DCS.
3. **Fichiers Tacview et autres simulateurs** : ils contiennent toutes les positions. Seul notre modèle filtre.

### Ce que ça impose
- **Le filtrage se fait sur le serveur.** L'exporteur maison (K3) passe donc dans la première version.
- **Une connexion Tacview directe reste un mode de confiance :** elle envoie tout à l'ordinateur du contrôleur, donc un tricheur pourrait le lire.
- **Chaque écart se mesure :** cibles vues à tort et cibles manquées, par type de radar (C18).

### Le choix du serveur : DCS ou notre modèle

DCS simplifie ses radars. Dans la [comparaison publiée par LotAtc](https://www.lotatc.com/documentation/principle/server/radar_comparison/), un Patriot de DCS voit un F-16 et un IL-76 à la même distance, environ 200 km. Un vrai radar verrait le gros avion de plus loin.

**Décision du 25 décembre 2026 :** l'administrateur du serveur choisit la source de détection, comme dans LotAtc.

| Réglage | Radars de la mission | Radars d'aérodrome, autres simulateurs |
|---|---|---|
| **DCS** (proposé par défaut) | On demande à DCS si ce radar détecte cette cible | Notre modèle |
| **Notre modèle** | Notre modèle : taille, angle, Doppler, relief | Notre modèle |

Le réglage est affiché chez tous les contrôleurs, pour que chacun sache quelle image il regarde.

---

## Les plus importantes

| Score | Id | Feature | V |
|---|---|---|---|
| **10** | A1 | Moteur GPU dédié : texte et lignes nets à tous les zooms, traces en fondu | 1 |
| **10** | B1 | Projection et déclinaison magnétique propres à chaque terrain DCS, vérifiées avec le cockpit | 1 |
| **10** | B2 | Tous les terrains DCS : pistes, côtes, villes | 1 |
| **10** | C6 | Masquage par le relief de DCS et courbure de la Terre | 1 |
| **10** | C12 | Une cible apparaît seulement si au moins un radar en service la détecte | 1 |
| **10** | C13 | Un écho reste un écho : ni type, ni nom, ni camp, ni nombre donnés gratuitement | 1 |
| **10** | E1 | Éditeur visuel par glisser-déposer, avec aperçu en direct | 1 |
| **10** | E6 | Anti-chevauchement stable, par priorité, sans masquer les symboles | 1 |
| **10** | G1 | Cap, distance et temps entre avions ou points, qui suivent les cibles | 1 |
| **10** | K3 | Exporteur DCS maison : détections, unités, météo, mission, sans Tacview payant | 1 |
| **10** | K4 | Le serveur filtre par camp, le client ne reçoit jamais le reste | 1 |
| **10** | N1 | Installation en un fichier, prêt en moins de deux minutes | 1 |
| **9** | A3 | Zoom vers le curseur, fluide, avec pavé tactile | 1 |
| **9** | B5 | Couches : anneaux, axes de piste gradués, points, routes, secteurs | 1 |
| **9** | C1 | Rotation d'antenne et mise à jour par balayage | 1 |
| **9** | C2 | Portée, plafond et cône aveugle par station | 1 |
| **9** | C3 | Primaire, secondaire et piste combinée, avec symboles distincts | 1 |
| **9** | C7 | Image faite de tous les radars de la mission : sol, navires, AWACS | 1 |
| **9** | C14 | Altitude affichée seulement avec un radar 3D ou une réponse du transpondeur | 1 |
| **9** | C15 | Radar détruit ou éteint : sa couverture disparaît tout de suite | 1 |
| **9** | C18 | Tests automatiques contre DCS : cibles vues à tort et cibles manquées | 1 |
| **9** | C21 | Source de détection choisie par le serveur : DCS ou notre modèle | 1 |
| **9** | D1 | États : non concerné, annoncé, coordonné, transfert entrant, assumé, transfert sortant, concerné | 1 |
| **9** | E2 | Un modèle par état et par niveau de détail : réduit, normal, survolé | 1 |
| **9** | F1 | Niveau, cap, vitesse et taux assignés par menu | 1 |
| **9** | G5 | Vecteur de vitesse et traces réglables, avec graduations par minute | 1 |
| **9** | J1 | Serveur partagé : tout le monde voit le même état, sans délai notable | 1 |
| **9** | J3 | Assumer, transférer, accepter, refuser, reprendre | 1 |
| **9** | K1 | Fichier Tacview (ACMI) | 1 |
| **9** | L4 | L'avion qui parle s'allume sur le radar | 1 |
| **9** | L5 | Radio intégrée par SRS (SimpleRadio Standalone) : écouter et parler sur plusieurs fréquences | 1 |
| **9** | M1 | Conflit à court terme, avec niveau autorisé pris en compte | 1 |
| **9** | N4 | Thèmes modifiables, avec contrôle du contraste | 1 |
| **9** | P1 | Protocole d'entrée ouvert, pour brancher n'importe quel simulateur | 1 |

**Score de 8 ou plus, mais prévues après la première version :**

- **D5** (8) Modes 1, 2, 3/A et C, avec les données SRS
- **I2** (8) PAR : site et azimut, limites, altitude de décision, écarts en clair
- **L1** (8) Le pilote voit qui contrôle, et sur quelle fréquence
- **R7** (8) Lignes BRAA persistantes, cap et temps d'interception

---

## 1. Les concurrents en un tableau

« ? » = rien trouvé dans les pages lues, ce qui ne prouve pas l'absence.

| | EuroScope | Aurora | CRC | vatSys | LotAtc | TRACS |
|---|---|---|---|---|---|---|
| Pour | VATSIM | IVAO | VATSIM USA | VATSIM Australie | DCS | DCS |
| Système | Windows | Windows, Mac/Linux en bêta incomplète | Windows | Windows | Windows, Mac, Linux | Windows, Mac, Linux |
| Libre | Non | Non | Non | Non | Non, payant | **Oui, GPL-3** |
| Éditeur d'étiquettes | Très complet, sans glisser-déposer | **Glisser-déposer** | ? | Fichiers XML | Glisser-déposer ou HTML | Non, réglages JSON |
| Alerte de conflit | Oui | Oui | Oui | Oui | ? | Oui |
| Altitude trop basse | Oui | ? | Non | Oui | ? | Oui |
| Strips | Basiques | Oui | Oui, web partagé | Oui | ? | Oui |
| Radar sol | Oui, mieux avec plugins | Oui, sans alertes trouvées | Oui, avec alertes | Oui | Vue aéroport | Oui |
| PAR | ? | **Oui, très réglable** | ? | ? | Oui | Oui |
| Porte-avions | Non | Non | Non | Non | En partie | **Oui** |
| Négociation entre contrôleurs | **Oui** | **Oui (Bay List)** | Oui | Oui | En partie | Oui |
| Relecture de session | **Oui, 2 à 32×** | Oui (pas sur Mac/Linux) | ? | Radio seulement, par plugin | ? | ? |
| Simulation radar | Bonne | Portées et plafonds | ? | ? | **Très poussée** | Approximative selon la source |
| Extensions | Plugins DLL | API locale | ? | Plugins C# | API Lua de mission | ? |

**Autres outils pour DCS :** SRC (gratuit, modification interdite, alpha), DCS Airspace (gratuit, usage non commercial, demande Olympus), DKS ATC (dans le navigateur, licence non vérifiée), sneaker (web, inactif depuis 2024).

---

## 2. Ce que disent les utilisateurs

### Logiciels civils, surtout EuroScope
| Reproche | Solidité | Ce qu'on en fait |
|---|---|---|
| Plantages, gels, régressions d'une version à l'autre | Forte, 6 discussions et plus | S1 à S6 |
| Profils, secteurs et chemins pénibles à installer | Forte, souvent ancienne | N1, N2 |
| Dépendance à des plugins qui cassent ou sont abandonnés | Forte | L'essentiel est intégré, plugins isolés (P3) |
| Rien de correct sur Mac et Linux | Forte | S5 |
| API de plugins trop limitée | Forte, une grande discussion | P1 à P4 |
| Transferts lents, état mal partagé entre contrôleurs | Moyenne | J1, J2 |
| Interface trop petite sur grand écran | Faible, 2 personnes | A8 |
| Inutilisable avec un lecteur d'écran | Faible, 1 personne | N8 |

### DCS
| Constat | Solidité | Ce qu'on en fait |
|---|---|---|
| Les pilotes ne savent jamais si quelqu'un contrôle | Forte | L1 à L3 |
| Contrôler ne rapporte rien : ni heures, ni grade, ni reconnaissance | 1 discussion, 2019 | O6 |
| Installation fragile, cassée par les mises à jour de DCS | Forte | S4, N1 |
| Le contrôleur voit trop de choses : type, armement, nombre exact | Forte | Règle n° 1, C1 à C21 |
| Prendre un poste pour espionner puis revenir voler | 1 discussion de 2017, gravité contestée | K8 |
| Caps et relèvements différents de ceux du cockpit | Plusieurs sources, dont LotAtc et SkyEye | B1 |
| Les instructions de roulage ne correspondent pas aux cartes | 1 personne, 2019 | H2 |
| Savoir qui est en train de parler | Demandé sur TRACS, existe chez AU et PL | L4 |
| Payer 25 € pour regarder de temps en temps | Moyenne | Logiciel libre, mode observateur (J9) |

---

## 3. Les features

### A. Affichage
| Id | Score | Feature | V | Origine |
|---|---|---|---|---|
| A1 | **10** | Moteur GPU dédié : texte et lignes nets à tous les zooms, traces en fondu | 1 | NEW |
| A3 | **9** | Zoom vers le curseur, fluide, avec pavé tactile | 1 | DEM |
| A5 | **8** | Plusieurs radars à la fois, chacun avec ses filtres et ses cartes | 1 | ES, AU, VS |
| A6 | **8** | Fenêtres détachables sur plusieurs écrans, une seule session | 1 | ES, AU |
| A8 | **8** | Taille de l'interface réglable, écrans 4K et ultra-larges | 1 | DEM |
| A2 | **7** | Rendu seulement quand quelque chose change, presque 0 % de processeur au repos | 1 | DEM |
| A4 | **7** | Vues enregistrées (centre, portée, cartes), rappel par une touche | 1 | CRC, ES, LA |
| A9 | **7** | Luminosité réglable par couche | 1 | CRC, LA |
| A15 | **7** | Nettoyage automatique : les détails s'effacent en dézoomant | 2 | NEW |
| A7 | **6** | Rotation de la vue, nord vrai ou magnétique | 1 | ES, AU, CRC |
| A11 | **6** | Relief ombré et courbes de niveau | 2 | LA, AU |
| A14 | **6** | Fenêtre d'approche en coupe et en plan | 2 | PL |
| A10 | **5** | Groupes de cartes affichés selon la piste ou la position | 2 | PL, CRC |
| A13 | **5** | Profil vertical : altitude selon la distance le long d'un axe ou d'une route | 2 | AU, PL |
| A16 | **5** | Annuler et rétablir les actions d'affichage | 2 | CRC |
| A12 | **4** | Fond satellite ou OSM | 2 | LA |
| A17 | **2** | Fenêtre de navigation avec minicarte | 3 | LA |

### B. Géographie et cartes
| Id | Score | Feature | V | Origine |
|---|---|---|---|---|
| B1 | **10** | Projection et déclinaison magnétique propres à chaque terrain DCS, vérifiées avec le cockpit | 1 | DEM |
| B2 | **10** | Tous les terrains DCS : pistes, côtes, villes | 1 | LA |
| B5 | **9** | Couches : anneaux, axes de piste gradués, points, routes, secteurs | 1 | tous |
| B3 | **8** | Balises, TACAN et ILS lus dans l'installation de DCS | 1 | NEW |
| B4 | **8** | Bullseye, repères et zones de la mission | 1 | LA, TR |
| B6 | **7** | Éditeur de cartes et de secteurs intégré, à la souris | 2 | NEW |
| B7 | **6** | Import GeoJSON, KML et fichiers de secteur EuroScope | 2 | CRC, LA |
| B10 | **6** | Zones activables à la main, par horaire ou selon les pistes, avec plancher et plafond | 2 | PL, VS |
| B8 | **5** | Import depuis OSM avec Casing, puis recalage sur le terrain | 2 | NEW |
| B9 | **5** | Altitudes minimales de guidage | 2 | AU, ES |
| B12 | **5** | Grilles MGRS et latitude/longitude | 2 | LA, TR |
| B11 | **4** | Procédures de départ et d'arrivée, filtrées par piste en service | 2 | AU |
| B13 | **3** | Cartes d'aérodrome en image, calées sur le radar | 3 | LA |

### C. Détection radar (règle n° 1)
| Id | Score | Feature | V | Origine |
|---|---|---|---|---|
| C6 | **10** | Masquage par le relief de DCS et courbure de la Terre | 1 | LA, DEM |
| C12 | **10** | Une cible apparaît seulement si au moins un radar en service la détecte | 1 | LA, DEM |
| C13 | **10** | Un écho reste un écho : ni type, ni nom, ni camp, ni nombre donnés gratuitement | 1 | LA, DEM |
| C1 | **9** | Rotation d'antenne et mise à jour par balayage | 1 | LA |
| C2 | **9** | Portée, plafond et cône aveugle par station | 1 | ES, AU |
| C3 | **9** | Primaire, secondaire et piste combinée, avec symboles distincts | 1 | ES, AU |
| C7 | **9** | Image faite de tous les radars de la mission : sol, navires, AWACS | 1 | ES, LA |
| C14 | **9** | Altitude affichée seulement avec un radar 3D ou une réponse du transpondeur | 1 | NEW |
| C15 | **9** | Radar détruit ou éteint : sa couverture disparaît tout de suite | 1 | NEW |
| C18 | **9** | Tests automatiques contre DCS : cibles vues à tort et cibles manquées | 1 | NEW |
| C21 | **9** | Source de détection choisie par le serveur : DCS ou notre modèle | 1 | LA |
| C4 | **8** | Piste prolongée puis perdue quand le contact disparaît | 1 | ES, PRO |
| C16 | **8** | Identité gagnée par l'IFF, un contact radio ou une déclaration, sinon « inconnu » | 1 | LA |
| C17 | **8** | Mode vérification après la mission : ce qui volait, ce qui était affiché, et pourquoi | 1 | NEW |
| C9 | **8** | Portée selon la taille et l'angle de l'avion, filtre Doppler et vitesse minimale | 1 | LA |
| C5 | **7** | Niveaux de réalisme choisis par le serveur, réaliste par défaut | 1 | LA |
| C8 | **7** | Avions proches vus comme un seul écho | 2 | DEM |
| C20 | **7** | Contacts reçus par liaison de données, marqués comme tels | 2 | LA |
| C11 | **6** | Cartes de couverture par altitude | 2 | LA |
| C19 | **6** | Imprécision de chaque radar : distance, azimut, altitude | 2 | NEW |
| C10 | **4** | Brouillage et échos parasites | 3 | NEW |

### D. Pistes et transpondeur
| Id | Score | Feature | V | Origine |
|---|---|---|---|---|
| D1 | **9** | États : non concerné, annoncé, coordonné, transfert entrant, assumé, transfert sortant, concerné | 1 | ES, PRO |
| D2 | **8** | Corrélation automatique avec le plan de vol, et à la main | 1 | ES, TR |
| D5 | **8** | Modes 1, 2, 3/A et C, avec les données SRS | 2 | LA, TR |
| D4 | **7** | Alerte 7500, 7600, 7700, IDENT et code en double | 1 | tous |
| D9 | **7** | Classement ami, ennemi, inconnu, partagé dans le camp | 2 | LA, TR |
| D3 | **6** | Attribution de codes par plage, sans doublon | 1 | ES, AU |
| D8 | **6** | Regroupement des patrouilles sous le leader | 2 | TR |
| D6 | **4** | Modes 4 et S | 2 | LA |
| D7 | **4** | Règles personnalisées : un code change la couleur et ajoute un texte | 2 | AU |
| D10 | **3** | Symboles militaires APP-6 | 3 | LA |

### E. Étiquettes
| Id | Score | Feature | V | Origine |
|---|---|---|---|---|
| E1 | **10** | Éditeur visuel par glisser-déposer, avec aperçu en direct | 1 | AU, LA |
| E6 | **10** | Anti-chevauchement stable, par priorité, sans masquer les symboles | 1 | PRO, LA |
| E2 | **9** | Un modèle par état et par niveau de détail : réduit, normal, survolé | 1 | ES |
| E3 | **8** | Actions réglables par champ : clic gauche, droit et milieu | 1 | ES, AU, DEM |
| E7 | **8** | Déplacement à la main, retour automatique | 1 | tous |
| E4 | **7** | Conditions : cacher, colorer ou remplacer un champ | 1 | NEW |
| E8 | **7** | Survol synchronisé entre radar, listes et strips | 1 | PRO |
| E5 | **5** | Copier un modèle d'un état à l'autre | 1 | AU |
| E10 | **5** | Texte libre et rappel personnel sur un avion | 2 | ES, PRO |
| E11 | **4** | Champ surligné chez les contrôleurs voisins | 2 | AU |
| E9 | **3** | Deux champs qui alternent au même endroit | 2 | AU, CRC |

### F. Donner des instructions
| Id | Score | Feature | V | Origine |
|---|---|---|---|---|
| F1 | **9** | Niveau, cap, vitesse et taux assignés par menu | 1 | tous |
| F2 | **7** | Cap assigné en tirant depuis l'avion, avec le virage dessiné | 1 | ES, AU |
| F4 | **7** | Tout faire au clavier : ligne de commande avec complétion | 1 | ES, CRC, TR |
| F6 | **7** | Test avant validation : le menu montre quel niveau crée un conflit | 2 | ES, PRO |
| F3 | **6** | Direct vers un point en cliquant dessus | 1 | ES, CRC |
| F5 | **6** | Alias de texte et raccourcis modifiables | 1 | ES, CRC |
| F9 | **6** | Niveau autorisé en jaune s'il n'est pas confirmé ou pas respecté | 2 | PRO, AU |
| F7 | **5** | Trajectoire de guidage à plusieurs branches dessinée sur la carte | 2 | AU |
| F8 | **3** | Route modifiable à la souris | 2 | VS, CRC |

### G. Outils et mesures
| Id | Score | Feature | V | Origine |
|---|---|---|---|---|
| G1 | **10** | Cap, distance et temps entre avions ou points, qui suivent les cibles | 1 | tous |
| G5 | **9** | Vecteur de vitesse et traces réglables, avec graduations par minute | 1 | tous |
| G3 | **8** | Séparation minimale prévue entre deux avions | 1 | ES, AU, VS |
| G10 | **7** | Recherche globale : avion, point, réglage, commande | 1 | LA, DEM |
| G9 | **7** | Zones et textes dessinés, partagés et enregistrés | 2 | AU, LA |
| G2 | **6** | Plusieurs mesures épinglées, avec liste pour les gérer | 1 | AU |
| G6 | **6** | Cercles de séparation autour d'un avion | 1 | CRC, AU |
| G4 | **5** | Caps proposés pour résoudre un conflit | 2 | AU |
| G7 | **4** | Temps restant jusqu'à un point choisi | 2 | AU |
| G8 | **4** | Minuteurs, dont l'espacement de sillage au décollage | 2 | AU, PRO |

### H. Sol et tour
| Id | Score | Feature | V | Origine |
|---|---|---|---|---|
| H4 | **7** | Pistes en service proposées selon le vent, modifiables et partagées | 1 | AU |
| H1 | **7** | Radar sol avec silhouettes à l'échelle et cap | 2 | LA, PL, AU |
| H2 | **7** | Taxiways et parkings nommés comme sur les cartes du jeu | 2 | DEM |
| H3 | **6** | États : mise en route, repoussage, roulage, alignement, décollage, atterrissage | 2 | ES, PL |
| H6 | **6** | Alerte d'incursion et de piste occupée | 2 | CRC, PL, PRO |
| H5 | **4** | Attribution des parkings, libres ou occupés | 2 | AU, PL |
| H7 | **4** | Alerte de clairances incompatibles : alignement contre atterrissage | 3 | PRO |
| H8 | **3** | Roulage, alignement ou décollage sans clairance | 2 | PL, PRO |
| H9 | **3** | Fermeture d'une piste ou d'un taxiway, partagée | 2 | CRC |
| H10 | **3** | Vue 3D depuis la tour | 3 | CRC, AU |

### I. Approche, séquencement et PAR
| Id | Score | Feature | V | Origine |
|---|---|---|---|---|
| I1 | **8** | Axes de finale avec distances et branches d'interception | 1 | ES, AU |
| I2 | **8** | PAR : site et azimut, limites, altitude de décision, écarts en clair | 2 | AU, LA, TR |
| I4 | **5** | Cônes d'espacement qui changent de couleur quand l'avion rattrape | 2 | CRC, PRO |
| I6 | **5** | Ordre d'arrivée partagé, avec temps à gagner ou à perdre | 2 | PL, VS |
| I7 | **5** | Circuits d'attente : pile, niveaux, temps passé | 2 | PL |
| I3 | **4** | Plusieurs PAR à la fois, réservés par contrôleur | 2 | LA |
| I9 | **4** | Phrases du PAR proposées au contrôleur en direct | 3 | NEW |
| I8 | **3** | Aide au virage vers la finale | 3 | PL |
| I5 | **2** | Cible fantôme pour deux pistes qui se croisent | 2 | AU, CRC |

### J. Coordination
| Id | Score | Feature | V | Origine |
|---|---|---|---|---|
| J1 | **9** | Serveur partagé : tout le monde voit le même état, sans délai notable | 1 | DEM, CRC |
| J3 | **9** | Assumer, transférer, accepter, refuser, reprendre | 1 | tous |
| J2 | **8** | Reprise après coupure, sans perdre ce qui est assigné | 1 | DEM |
| J4 | **6** | Prochain secteur prévu et transfert en un clic | 2 | AU, ES |
| J5 | **6** | Négocier niveau, point ou cap : proposer, accepter, contre-proposer | 2 | ES, AU, PL |
| J9 | **6** | Mode observateur, pour apprendre ou surveiller | 2 | DEM |
| J8 | **5** | Discussion entre contrôleurs, par groupe ou en privé | 2 | LA, AU |
| J6 | **4** | Secteurs réattribués tout seuls selon les présents | 2 | ES |
| J7 | **4** | Demande de survol d'un secteur voisin (point-out) | 2 | CRC, TR |
| J10 | **4** | Relève : passer tout son poste à un autre | 2 | NEW |

### K. Serveur DCS et sécurité
| Id | Score | Feature | V | Origine |
|---|---|---|---|---|
| K3 | **10** | Exporteur DCS maison : détections, unités, météo, mission, sans Tacview payant | 1 | TR, LA |
| K4 | **10** | Le serveur filtre par camp, le client ne reçoit jamais le reste | 1 | LA |
| K1 | **9** | Fichier Tacview (ACMI) | 1 | NEW |
| K2 | **8** | Tacview en direct, avec mot de passe, filtré par notre modèle radar | 1 | TR |
| K7 | **8** | Connexion chiffrée, un seul port à ouvrir | 1 | LA, DEM |
| K11 | **7** | Effet mesuré sur les performances du serveur, affiché | 1 | NEW |
| K5 | **7** | Import des missions `.miz` sans révéler le camp adverse | 2 | TR |
| K6 | **7** | Droits par personne : observateur, contrôleur, instructeur, admin | 2 | LA |
| K8 | **5** | Annonce dans le chat quand quelqu'un prend ou quitte un poste | 2 | DEM |
| K9 | **5** | Interdire d'être pilote et contrôleur de camps opposés | 2 | LA, DEM |
| K10 | **4** | Mises à jour automatisables avec DCSServerBot | 2 | DEM |

### L. Lien avec les pilotes et radio
| Id | Score | Feature | V | Origine |
|---|---|---|---|---|
| L4 | **9** | L'avion qui parle s'allume sur le radar | 1 | AU, PL, DEM |
| L5 | **9** | Radio intégrée par SRS (SimpleRadio Standalone) : écouter et parler sur plusieurs fréquences | 1 | LA, CRC |
| L1 | **8** | Le pilote voit qui contrôle, et sur quelle fréquence | 2 | DEM |
| L2 | **7** | ATIS : lettre, piste, vent, QNH, voix de synthèse sur SRS | 2 | LA, AU, DEM |
| L6 | **6** | Autorisations et codes envoyés au pilote dans le jeu | 2 | NEW |
| L3 | **4** | Message automatique à l'entrée dans un secteur contrôlé | 2 | AU |
| L7 | **4** | Demande du pilote par le menu F10, visible sur le radar | 3 | NEW |
| L9 | **4** | Assistant vocal quand personne ne contrôle, qui passe la main à l'humain | 3 | DEM |
| L8 | **2** | Appels directs entre contrôleurs | 3 | AU, VS |

### M. Alertes
| Id | Score | Feature | V | Origine |
|---|---|---|---|---|
| M1 | **9** | Conflit à court terme, avec niveau autorisé pris en compte | 1 | tous |
| M7 | **7** | Règles FAA : le rouge pour l'urgence, jamais la couleur seule | 1 | PRO |
| M3 | **7** | Altitude trop basse, selon le vrai relief | 2 | ES, VS, TR |
| M2 | **6** | Seuils par tranche d'altitude, zones où l'alerte se tait | 1 | ES, AU |
| M8 | **6** | Accusé de réception, son réglable, historique | 1 | CRC, ES |
| M5 | **6** | Écart avec le niveau ou la route autorisés | 2 | ES, PL, AU |
| M4 | **5** | Entrée dans une zone active | 2 | PL, VS |
| M6 | **4** | Conflit à moyen terme, avec graphique distance/temps | 3 | PL, PRO |

### N. Prise en main et réglages
| Id | Score | Feature | V | Origine |
|---|---|---|---|---|
| N1 | **10** | Installation en un fichier, prêt en moins de deux minutes | 1 | DEM |
| N4 | **9** | Thèmes modifiables, avec contrôle du contraste | 1 | NEW |
| N2 | **8** | Profil complet dans un seul fichier, partageable | 1 | DEM |
| N3 | **8** | Profils prêts : européen, américain, militaire, débutant | 1 | NEW |
| N6 | **7** | Tutoriel intégré, avec du trafic simulé | 2 | SIM |
| N5 | **6** | Couleurs pour daltoniens | 1 | LA, PRO |
| N7 | **6** | Français et anglais | 1 | Casing |
| N9 | **5** | Unités au choix, dont métriques | 1 | PL, DEM |
| N8 | **4** | Navigation au clavier et lecteur d'écran pour listes et fenêtres | 2 | DEM |
| N11 | **4** | Rechargement immédiat des fichiers modifiés | 2 | NEW |
| N10 | **3** | Mode diffusion : noms et serveur masqués | 2 | AU |

### O. Relecture et entraînement
| Id | Score | Feature | V | Origine |
|---|---|---|---|---|
| O1 | **8** | Enregistrement automatique de chaque session | 1 | ES, AU |
| O2 | **8** | Relecture : pause, vitesse, saut dans le temps | 1 | ES, AU |
| O5 | **7** | Trafic simulé qui obéit aux ordres, sans DCS | 2 | ES, LA, SIM |
| O3 | **6** | Relecture des actions du contrôleur et de la radio | 2 | NEW |
| O4 | **5** | Transformer un moment réel en exercice | 2 | SIM, ES |
| O6 | **5** | Carnet du contrôleur : heures, avions pris en charge, bilans | 2 | DEM |
| O7 | **4** | Mode instructeur : ajouter des avions et des pannes | 3 | LA, CRC |
| O8 | **2** | Pilotes simulés à la voix | 3 | SIM |

### P. Extensions
| Id | Score | Feature | V | Origine |
|---|---|---|---|---|
| P1 | **9** | Protocole d'entrée ouvert, pour brancher n'importe quel simulateur | 1 | NEW |
| P2 | **6** | API locale avec événements en temps réel | 2 | AU, DEM |
| P3 | **5** | Plugins isolés : un plantage ne ferme pas le radar | 2 | DEM |
| P4 | **5** | Champs, listes, outils et dessins ajoutés par plugin | 2 | ES, DEM |
| P5 | **5** | MSFS et X-Plane | 3 | NEW |
| P8 | **4** | Strips et listes sur tablette, dans le navigateur | 3 | CRC, PL |
| P6 | **2** | Trafic réel ADS-B | 3 | NEW |
| P7 | **2** | Stream Deck | 3 | LA |

### Q. Listes et strips
| Id | Score | Feature | V | Origine |
|---|---|---|---|---|
| Q1 | **8** | Listes d'arrivées, de départs et de secteur | 1 | tous |
| Q2 | **7** | Colonnes, tris, filtres et couleurs au choix | 1 | ES, AU |
| Q6 | **6** | Plan de vol simplifié, créé par le contrôleur | 1 | TR |
| Q3 | **6** | Tableau de strips avec baies par poste | 2 | CRC, VS, TR |
| Q7 | **6** | Plans de vol tirés de la mission | 2 | TR, LA |
| Q4 | **5** | Strips partagés, poussés d'un poste à l'autre | 2 | CRC |
| Q5 | **2** | Strip fantôme : le même vol visible dans deux baies | 3 | PRO |

### R. Porte-avions et militaire
| Id | Score | Feature | V | Origine |
|---|---|---|---|---|
| R7 | **8** | Lignes BRAA persistantes, cap et temps d'interception | 2 | LA, TR |
| R1 | **7** | Vue centrée sur le bateau, qui suit son cap | 2 | TR |
| R5 | **7** | PAR sur porte-avions, qui suit le pont | 2 | LA, TR |
| R2 | **6** | Approches Case I, II et III | 2 | TR |
| R3 | **6** | Pile d'attente avec heures de poussée et conflits de niveau | 2 | TR |
| R8 | **6** | Mode GCI et AWACS : picture, déclarations, menaces | 3 | TR, LA |
| R4 | **5** | Tableau de récupération partagé | 2 | TR |
| R6 | **5** | Ravitailleurs, zones d'attente et d'exercice | 2 | NEW |
| R9 | **4** | Notes d'appontage pour le LSO | 3 | SIM |

### S. Qualité technique
| Id | Score | Feature | V | Origine |
|---|---|---|---|---|
| S1 | **8** | Objectif : 500 avions avec étiquettes à 144 images/s | 1 | NEW |
| S3 | **8** | Sauvegarde continue, reprise après un plantage | 1 | DEM |
| S4 | **8** | Tests rejoués sur des enregistrements après chaque mise à jour de DCS | 1 | DEM |
| S2 | **7** | Test de performance automatique à chaque version | 1 | NEW |
| S5 | **7** | Windows, Mac et Linux au même niveau | 1 | DEM |
| S6 | **6** | Petites mises à jour fréquentes, retour possible à la version d'avant | 2 | DEM |

---

## 4. La première version

La colonne « 1 » fait déjà beaucoup. Je la découperais en quatre étapes utilisables.

| Étape | Contenu | Ce que tu peux faire |
|---|---|---|
| **1a. Voir** | A1 à A3, A7, A8, B1, B2, B5, C1 à C4, C6, C9, C13, C14, G1, G5, K1, O2, S1, S2 | Rejouer une mission et ne voir que ce que le radar voyait |
| **1b. Personnaliser** | E1 à E8, N2 à N5, N7, N9, A4 à A6, A9, G10 | Fabriquer son propre écran |
| **1c. Contrôler** | D1 à D4, F1 à F5, G2, G3, G6, I1, M1, M2, M7, M8, Q1, Q2, Q6, H4, B3, B4, C5, C7, C12, C15 à C18, C21, K2 à K4, K11, L4, L5 | Tenir une approche sur un vrai serveur |
| **1d. À plusieurs** | J1 à J3, K7, O1, P1, N1, S3 à S5 | Ouvrir une session avec son escadron |

---

## 5. Ce que DCS permet ou non

| Donnée | Moyen | Limite |
|---|---|---|
| Positions | Tacview en direct, export Lua, Olympus, DCS-gRPC | Le serveur peut couper l'export d'objets |
| Tacview en direct | Port TCP 42674 | Demande Tacview Advanced, payant |
| Détection par DCS | Par radar, limitée au radar : détectée ou non, dernière position, heure, type connu ou non | Côté serveur seulement, coût à mesurer |
| Relief de DCS | Hauteur du sol et ligne de vue entre deux points | Côté serveur, les bâtiments ne comptent pas |
| Transpondeur | SRS | Joueurs connectés à SRS seulement, jamais l'IA |
| Qui parle | Se connecter à SRS comme client | Faisable d'après l'étude, à vérifier par un essai |
| Météo | Fichier de mission, ou DCS-gRPC côté serveur | Pas d'accès trouvé aux nuages ou à la visibilité en direct |
| Mission `.miz` | Fichier zip à lire | Contient les deux camps : à filtrer |
| Piste en service | Pas d'appel direct trouvé | À déduire du vent, corrigeable à la main |
| Balises et ILS | Fichiers de l'installation de DCS | DCS doit être installé, les fichiers changent avec les versions |
| Messages aux pilotes | Installation côté serveur | Les menus F10 identifient le groupe, pas le joueur |

---

## 6. Limites de l'étude

- Aurora : manuel complet et manuel avancé lus dans Chrome, version anglaise du 18 octobre 2026 pour le second. La fin du manuel avancé (raccourcis) n'a pas été lue.
- EuroScope : manuel officiel 3.2.12. Une version 3.2.14 existe, seul son journal des changements a été lu.
- TopSky : manuels 2.4, il existe des versions plus récentes.
- LotAtc : documentation de la 3.0 bêta. Des reproches anciens peuvent être corrigés.
- Forum DCS : quelques discussions lues directement, les autres seulement par résumés de recherche. Reddit et les Discord privés n'ont pas été lus.
- Avis sur vatSys, CRC, Aurora, TRACS et SRC : presque rien trouvé.
- Aucun de ces logiciels n'a été installé ni essayé.

## 7. Sources principales

- EuroScope : [manuel](https://www.euroscope.hu/documents/EuroScopeUsersManual.3.2.12.0.pdf), [retours sur la 3.2.11](https://forum.vatsim.net/t/euroscope-3-2-11-and-community-feedback/10746), [retours sur la 3.2.12](https://forum.vatsim.net/t/euroscope-3-2-12-and-community-feedback/11445), [demandes sur l'API](https://forum.vatsim.net/t/euroscope-plug-in-api-upgrade/4936)
- Plugins : [TopSky](https://github.com/SpyrosTTK/HvACC-Settings/tree/HEAD/LGGG/Plugins/TopSky/Documentation), [vSMR](https://github.com/pierr3/vSMR/wiki), [RDF](https://github.com/KingfuChan/RDF), [AMAN](https://github.com/EvenAR/aman-dman), [UK Controller Plugin](https://github.com/VATSIM-UK/uk-controller-plugin)
- Aurora : [manuel](https://wiki.ivao.aero/fr/home/devops/manuals/Aurora_Manual), [fonctions avancées](https://wiki.ivao.aero/en/home/devops/manuals/advanced_aurora_functions), [Mac et Linux](https://wiki.ivao.aero/en/home/devops/manuals/aurora-linux-mac), [API](https://wiki.ivao.aero/en/home/devops/manuals/Aurora-3rd-parties-documentation)
- Détection dans DCS : [cible détectée](https://wiki.hoggitworld.com/view/DCS_func_isTargetDetected), [liste des cibles](https://wiki.hoggitworld.com/view/DCS_func_getDetectedTargets), [ligne de vue](https://wiki.hoggitworld.com/view/DCS_func_isVisible), [état du radar](https://wiki.hoggitworld.com/view/DCS_func_getRadar)
- [CRC](https://docs.virtualnas.net/crc/overview/), [vatSys](https://virtualairtrafficsystem.com/docs/), [LotAtc](https://www.lotatc.com/documentation/), [TRACS](https://github.com/denimchickensoft/TRACS), [SRC](https://github.com/Wizxrd/StandaloneRadarControl), [Olympus](https://github.com/Pax1601/DCSOlympus), [SkyEye](https://github.com/dharmab/skyeye)
- Forum DCS : [GCI plus réaliste](https://forum.dcs.world/topic/287846-request-more-realistic-gciawacs-map-mode/), [contrôle humain sur les serveurs](https://forum.dcs.world/topic/213356-live-atc-dcs-servers/), [triche par le poste GCI](https://forum.dcs.world/topic/158485-the-problem-with-gciforward-observer-cheat/), [module ATC](https://forum.dcs.world/topic/367909-atc-module/), [écarts d'angle dans LotAtc](https://forum.dcs.world/topic/234440-lotatc-official-post/)
- Relèvements : [SkyEye 586](https://github.com/dharmab/skyeye/issues/586), [594](https://github.com/dharmab/skyeye/issues/594), [618](https://github.com/dharmab/skyeye/issues/618)
- Eurocontrol EEC 292 (1995), position de travail tour (2020), anti-chevauchement des étiquettes (2000) ; FAA-HF-STD-010A (2020)
