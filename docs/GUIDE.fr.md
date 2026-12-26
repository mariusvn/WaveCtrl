# Guide de WaveCtrl

[In English](GUIDE.md) · [Formats de fichiers](FORMATS.md) (en anglais)

WaveCtrl est un radar de contrôle aérien pour DCS World. Pas besoin de connaître le métier pour lire cette page : une dizaine de minutes suffit.

Un point à savoir tout de suite. Pour l'instant, WaveCtrl montre des **enregistrements**, et des missions que Tacview envoie pendant qu'elles se jouent. Les avions suivent leur propre route : ils ne vous obéissent pas, sauf si un pilote humain vous entend. Vous exercez votre œil, vos décisions et vos phrases, puis le débriefing montre ce que vous ne pouviez pas voir.

## Démarrer en deux minutes

Prenez l'installeur de votre système dans les [versions publiées](https://github.com/mariusvn/WaveCtrl/releases). La première fois sur macOS, ouvrez le programme depuis Réglages Système → Confidentialité et sécurité → Ouvrir quand même.

Pour le compiler vous-même, installez Rust depuis [rustup.rs](https://rustup.rs), puis, dans le dossier du projet :

```bash
cargo run --release -p wavectrl
```

La première compilation est longue, les démarrages suivants non. Sur une Debian ou une Ubuntu nue, lancez une fois `sh tools/setup-linux.sh` avant.

**La langue.** Le programme démarre dans celle de votre système. S'il est en anglais : **File > Preferences… > Language**, choisissez Français, fermez et relancez. Les images de ce guide montrent l'interface anglaise.

![La carte d'accueil](progress/welcome.png)

### S'entraîner sans DCS

Cliquez **S'entraîner sans DCS** sur la carte d'accueil. Quinze minutes de trafic inventé autour de Senaki, en Géorgie, se mettent en route. Vous tenez Senaki Approach. Espace met en pause, la ligne du haut fait avancer ou reculer dans le temps.

Trois moments à voir :

| Heure | Ce qui se passe |
|---|---|
| 09:42 | `HAWG41` et `UZI31` sont en finale à Kobuleti : ouvrez **Approche** (F4) |
| 09:43 | un conflit entre `DODGE11` et `HERKY51` |
| 09:48 | `COLT21` se pose à Kobuleti après un break |

### Ouvrir un de vos vols

Tacview enregistre les missions DCS dans des fichiers `.acmi`. Ouvrez-en un avec Ctrl+O, ou déposez-le sur la fenêtre ; `.zip.acmi`, `.zip` et `.txt` marchent aussi. Les radars du camp **bleu** présents dans l'enregistrement (radars de veille, AWACS, radars de recherche des sites sol-air, navires) deviennent les vôtres.

Un enregistrement DCS ne contient ni code transpondeur, ni plan de vol. Donc :
- les avions s'appellent `P4001`, `P4002`… et non par leur indicatif ;
- ceux de votre camp répondent quand même en mode 4 aux radars qui le demandent : un disque au lieu d'une croix, et **Ami** dans le panneau Vol, sans nom ni type ;
- leur altitude n'est connue que si un radar capable de la mesurer les voit, un AWACS par exemple ;
- vous les contrôlez comme n'importe quel vol, à la souris ou par la ligne de commande : `P4001 C160 H090` prend l'avion en charge et lui donne un niveau et un cap. Quand vous savez qui c'est, **Identifier…** lui donne un nom ou un plan de vol.

Ce que vous faites sur un enregistrement est gardé. À la prochaine ouverture, vous reprenez en pause, là où vous vous étiez arrêté. **Session > Oublier ce que j'ai fait** remet tout à zéro ; l'ancien fichier est mis de côté dans le dossier `sessions`, pas effacé.

### Cartes et montagnes

![Le golfe Persique, avec un trafic inventé](progress/persian-gulf.png)

Le programme contient douze théâtres de DCS : Caucase, golfe Persique, Nevada, Syrie, Normandie avec la Manche, Mariannes, Sinaï, Kola, Afghanistan, Irak, Atlantique Sud et Allemagne. Un enregistrement s'ouvre de lui-même sur le bon, autour de l'aérodrome que votre camp utilise, avec ses côtes, ses aérodromes, ses pistes et ses montagnes. La barre d'état indique « Terrain : Copernicus, mailles de 500 m ».

- **Les montagnes cachent les avions.** Ce sont les vraies, une hauteur tous les 500 à 800 m, pas celles de DCS : une crête peut cacher un peu plus ou un peu moins. Un fichier `.terrain` à côté de l'enregistrement passe avant ([format](FORMATS.md#terrain-file)). Hors de ces théâtres, la barre d'état indique « Pas de terrain : le relief ne cache rien », et les radars voient comme au-dessus d'une mer plate.
- **Piste en service.** D'abord la plus longue, puis celle où les radars voient le trafic se poser, ou celle qui est face au vent quand un exercice le donne. Choisissez-en une autre dans la barre d'information ou dans les réglages d'Approche : elle reste.
- **Radars d'aérodrome.** Un enregistrement ne dit pas quels aérodromes en ont un ; aucun n'en a donc. Dans les réglages d'Approche, **Radar** donne un radar d'approche de 60 NM à l'aérodrome affiché ; l'enregistrement est alors rouvert avec lui. Sans aucun radar dans votre camp, le scope reste vide.
- Les vrais théâtres ont leur espace aérien (panneau **Secteurs**), mais ni point ni route : ajoutez ceux de votre groupe avec [un fichier](#les-procédures-de-votre-groupe).

### Suivre une mission pendant qu'elle se joue

<!-- live -->

Tacview peut envoyer une mission pendant qu'elle se joue (sa *télémétrie en temps réel*). Choisissez **Fichier > Se connecter à un serveur…**, tapez l'adresse de l'ordinateur qui l'envoie, le port (42674 s'il n'a pas été changé) et le mot de passe s'il y en a un, puis choisissez votre camp. Depuis un terminal : `wavectrl --connect 10.0.0.2`.

- Ce que vous voyez a une à cinq secondes de retard ; la barre d'état dit combien. Vous pouvez revenir en arrière ; **En direct** vous ramène au présent.
- Si la liaison est coupée, le programme réessaie tout seul.
- Le **Débriefing** reste fermé jusqu'à la fin de la mission, ou jusqu'à ce que vous la quittiez : il vous montrerait l'ennemi.
- Ce que vous faites pendant une mission en direct n'est pas gardé.

Tout ceci a été essayé avec DCS et Tacview sur le même ordinateur. Si la liaison échoue, dites-le-nous.

### Contrôler à plusieurs

<!-- together -->

Plusieurs contrôleurs, chacun chez soi, sur le même ciel : mêmes avions, mêmes numéros, une ligne vocale et des messages. Un seul est relié à DCS ; les autres n'ont besoin ni de DCS ni de Tacview.

**Ouvrir une session.** Reliez-vous à la mission (ci-dessus), puis **Session > Travailler à plusieurs…**, votre nom, **Ouvrir la session**. Vous obtenez un code pour les bleus et un pour les rouges : collez-les sur Discord. Le programme ouvre lui-même le port de votre box (UPnP) et vous dit si cela a marché. Sinon, ouvrez à la main le port TCP 10320, ou passez par un réseau privé comme Tailscale.

**Rejoindre.** **Rejoindre une session…** sur la carte d'accueil, collez le code, choisissez vos positions.

**Les positions.** Cliquez-en plusieurs pour les tenir ensemble, chacune sur ses fréquences : la radio écoute et parle sur toutes à la fois (le panneau **Radio** permet d'en couper). Une position que personne ne tient est fermée : personne ne répond pour elle. Un clic sur **Position**, en haut, change à tout moment ce que vous tenez, et les fréquences s'y corrigent pour tout le monde. **Une autre…** en crée une.

**Plusieurs positions à la fois.** Rien n’est « top down » : chacune garde ses fréquences, ses vols et ses zones, et les étiquettes disent laquelle des vôtres a un vol.
- **Prendre pour …** nomme la position qui prend un vol libre : celle dont le pilote utilise la fréquence, sinon votre tour si le vol est bas et près de son terrain, sinon celle des vôtres qui garde la zone où il vole, sinon la principale. Les trois points le donnent à une autre. Une arrivée sur zone va à celle des vôtres qui garde cette zone.
- Quand un vol continue vers une autre de vos positions, **Passer à …** vient avant les voisins.
- Dans **Contrôleurs**, vos positions sont en tête, avec leur nombre de vols. Un clic sur l’une permet de ne parler que sur ses fréquences, d’en faire la principale, ou de la fermer.
- **En fermer une** demande ce que deviennent ses vols : ils passent à votre position principale, ou restent à celle que vous fermez. Qui l’ouvre ensuite les y retrouve ; c’est ainsi que vous donnez une position à quelqu’un qui arrive. Ses fréquences ne s’entendent plus, et les autres gardent leurs réglages.
- Un message dit au nom de quelle position il est écrit : celle qui a le vol, ou celle à qui on avait écrit.

| Vous voulez | Faites |
|---|---|
| Prendre un vol libre | un ordre suffit, ou F6 |
| Le passer à un voisin | **Transférer à…** dans le panneau Vol : il accepte, refuse ou le passe à un autre |
| Le passer à une autre de vos positions | les trois points, puis la position marquée « aussi à vous » : c'est immédiat. L'étiquette dit laquelle l'a |
| Donner un ordre au vol d'un voisin | le programme vous dit avec qui il est : **Demander**, ou **Le faire quand même** |
| Montrer un vol sans le donner | les trois points, **Signaler à** |
| Parler à un contrôleur | maintenir le micro de sa ligne, dans **Contrôleurs** ; **T** répond au dernier qui vous a parlé, sinon parle à tous. Les pilotes n'entendent pas |
| Écrire | panneau **Messages** (Ctrl+M) ; si un vol est choisi, le message porte sur lui |
| Montrer un endroit, noter, dessiner | clic droit sur la carte ; **D** dessine une ligne ou une zone |
| Dire la piste, le vent, la pression | clic sur l'aérodrome dans la barre du haut |
| Annuler | Ctrl+Z reprend votre dernier geste, jamais celui d'un autre |

**Les zones de tir (NTTR).** Au Nevada, les postes de Nellis, **Blackjack** et les 55 zones sont prêts. Un vol arrive chez Blackjack : **Enregistrer l'arrivée…** (F9), les zones, l'heure de fin, **Autorisé tactique** ; la zone devient active pour tout le monde. **Enregistrer le départ**, puis transférez. Une zone se prête et se redemande depuis sa fiche (clic sur son nom, ou panneau **Zones**). Le programme prévient quand un avion y va sans autorisation ou y reste après l'heure. Ailleurs, dessinez une zone et choisissez **En faire une zone gérée…**.

**Si la liaison se coupe**, le trafic continue par prédiction, en pointillés, puis s'efface ; tout revient tout seul, et votre place vous attend trois minutes, sauf si un collègue la reprend, avec ses vols. Si le serveur relance une mission, tout le monde suit, avec le même code.

**Un serveur permanent**, sans fenêtre, à côté de DCS : ses codes ne changent jamais.

```bash
wavectrl --serve --connect 127.0.0.1 --name "Mon groupe"
```

Il écrit ses codes, et les garde dans `server/codes.txt` parmi [vos fichiers](#vos-fichiers). Ajoutez `--router` pour qu'il ouvre le port de la box, `--port` et `--tacview-password` au besoin.

## Ce que l'écran montre, et ce qu'il ne montre pas

![La vue Contrôle](progress/control.png)

La règle du programme : **si un radar de votre camp détecte un avion, vous le voyez. Si aucun ne le détecte, vous ne le voyez pas.**

Un écho reste un écho. Un radar donne une position ; il ne dit pas « Su-27, hostile ». Vous ne voyez que ce que quelque chose ou quelqu'un a vraiment donné :

| Source | Ce que vous apprenez |
|---|---|
| Écho d'un radar simple | une position, puis une vitesse. L'altitude s'écrit `---` |
| Écho d'un radar 3D, comme un AWACS | l'altitude en plus |
| Transpondeur | son code et son altitude |
| Code qui correspond à un plan de vol | indicatif, type, route |
| Réponse valide en mode 4 | un ami, rien de plus. L'absence de réponse ne prouve rien |
| Vous | ce que vous déclarez : hostile, neutre, un nom, un nombre d'avions |

**Pourquoi un avion disparaît.** Le programme calcule ce que chaque radar reçoit, à chaque tour d'antenne : l'onde part, se courbe au-dessus des crêtes, rebondit sur l'avion et revient au milieu des échos du sol. Un avion est donc rarement visible ou caché pour de bon :
- derrière une crête ou sous l'horizon, il s'efface d'abord, et peut revenir un tour ou deux ;
- vu de face il est petit, de côté il jette un éclat ;
- en stationnaire, ou en travers du faisceau d'un AWACS, le radar le prend pour le sol. Un vieux radar peut encore voir les pales d'un hélicoptère ;
- trop loin, juste au-dessus du radar, ou noyé dans les échos d'une montagne, il est perdu ;
- en formation serrée, deux avions peuvent ne faire qu'un écho.

Un transpondeur s'entend même quand l'appareil est en stationnaire, mais pas à travers une montagne, et il peut se taire un tour ou deux quand l'avion vire serré : son antenne est sous le ventre. Un radar peut aussi être détruit.

**Un nouvel écho attend.** Un avion sans transpondeur apparaît à son deuxième ou troisième écho, un peu après le premier : avant, ce pourrait être un rocher.

Quand plus aucun radar ne le voit, son symbole devient une croix en pointillés, qui avance au jugé. L'étiquette écrit `CST` et le nombre de secondes. Au bout d'une minute, il est retiré.

**Les symboles.** Un disque répond avec son transpondeur. Une croix n'est qu'un écho. Une pointe de flèche orange a été déclarée hostile. Les petits points sont les positions passées. Le trait devant montre où l'avion sera dans une minute.

**Les bords.** Les nombres autour de l'écran sont les relèvements magnétiques depuis le centre des cercles. Un vol aligné avec 060 est au 060 de ce point.

**La barre d'état.** Sous la souris : latitude et longitude, relèvement et distance depuis votre aérodrome et depuis le bullseye. Ensuite ce que vous changez le plus : portée, vecteurs vitesse, traînées, niveaux. Cliquez pour choisir, ou tournez la molette sur les trois premiers.

**Le filtre de niveaux** (L) allège un écran chargé. Les avions hors des niveaux choisis gardent leur symbole, plus pâle, sans étiquette, vecteur ni traînée : un radar les voit, donc ils ne disparaissent jamais. Vos vols, ceux qui sont annoncés ou que vous gardez en vue, les conflits, les hostiles, les suspects, les urgences et les échos sans altitude restent entiers ; celui sous la souris aussi. La barre d'état est en jaune tant que le filtre est actif, et il est éteint à chaque démarrage.

## Lire une étiquette

```
COLT21 KB          indicatif, secteur suivant
096▼ OSTIR 34      niveau 9 600 ft, en descente ; va vers OSTIR ; 340 nœuds
060                niveau autorisé : vous lui avez dit 6 000 ft
H120               cap que vous avez donné ; S250 serait une vitesse
```

Les niveaux sont en centaines de pieds, les vitesses en dizaines de nœuds. Le niveau autorisé ne s'écrit que s'il diffère du niveau actuel. Il passe au jaune après une minute si l'avion ne s'y dirige pas. Un niveau rose est demandé par le secteur suivant : répondez dans le panneau **Coordination**.

L'étiquette sous la souris s'ouvre et en dit plus. `cfl`, `xfl`, `ahdg` et `asp` sont les places vides du niveau autorisé, du niveau de sortie, du cap et de la vitesse : cliquez-les pour en donner un.

| Couleur | Le vol |
|---|---|
| Gris | ne vous concerne pas, ou est un écho inconnu |
| Saumon | est annoncé : il va entrer dans votre secteur |
| Blanc | est **pris en charge** : il est à vous, sur votre fréquence |
| Ocre | vous intéresse encore : vous l'avez transféré, ou vous le gardez en vue |
| Orange | a été déclaré hostile |
| Rouge | est en conflit |

Faites glisser une étiquette pour la déplacer : elle y reste. **Trafic > Replacer les étiquettes** annule. Quand l'écran est encombré, certaines étiquettes se réduisent à une ligne, ou à rien : zoomez, ou passez la souris sur l'avion.

## Donner une autorisation

Prenez le vol : cliquez-le, puis F6 (**Prendre en charge**), ou clic du milieu sur son indicatif. Un ordre donné par un menu ou par la ligne de commande le prend tout seul ; pas la molette ni le glisser, trop faciles à faire par accident. Quand vous avez fini, F7 (**Transférer**) le donne au secteur suivant. Entre les deux, choisissez la manière qui vous plaît.

**1. L'étiquette.** Cliquez le niveau, le cap, la vitesse ou le point : un menu s'ouvre. Celui des niveaux regarde cinq minutes devant et dit où mène chaque niveau : « Libre », la distance à un autre avion en jaune, « Conflit avec… » en rouge.

| Clic sur | Gauche | Milieu | Droit |
|---|---|---|---|
| Indicatif | montre le vol dans le panneau Vol | prend en charge | transfère, tout de suite |
| Secteur suivant | transfère, tout de suite | | |
| Niveau, niveau autorisé | menu des niveaux | autorise le niveau où il est | menu du niveau de sortie |
| Point | menu des directes | | |
| Cap, vitesse | leur menu | | |

**2. Glisser.** Tirez le *symbole* d'un vol pris en charge : le virage se dessine, et le cap est donné quand vous relâchez. Avec Maj, le cap se règle au degré au lieu de cinq en cinq. Relâchez sur un point ou un aérodrome pour l'y envoyer en direct. Revenez sur le symbole, ou appuyez sur Échap, pour ne rien donner.

**3. La molette.** Sur un niveau, un cap ou une vitesse d'un vol pris en charge, un cran vaut 10. Partout ailleurs, la molette zoome.

**4. La ligne de commande.** Entrée, tapez, lisez ce qui a été compris, Entrée. `ENFLD11 C160 S250` donne deux ordres. Le début de l'indicatif suffit s'il n'y a qu'un vol possible, et il est inutile pour le vol choisi. La flèche du haut rappelle les lignes précédentes.

| Mot | Ordre |
|---|---|
| `A` | prendre en charge |
| `C160` | autorisé au niveau 160 (16 000 ft) |
| `H090`, `H` | cap magnétique ; seul : navigation propre |
| `S250`, `S` | vitesse en nœuds ; seul : vitesse libre |
| `D VEKTA` | direct vers un point ou un aérodrome (`KBL`) |
| `D ILS07` | retour à l'ILS de son plan de vol |
| `X180` | niveau de sortie, convenu avec le secteur suivant |
| `T`, `T KC` | transférer au secteur suivant, ou à celui que vous nommez |
| `R` | libérer |
| `SI`, `BL`, `BR` | arrive en directe, break à gauche, break à droite |
| `N texte` | une note ; elle prend tout le reste de la ligne |
| `UNKNOWN` `NEUTRAL` `SUSPECT` `HOSTILE` `AFRIEND` `FRIEND` | ce qu'est un écho : inconnu, neutre, suspect, hostile, ami présumé, ami. `PENDING` retire ce qui a été dit |
| `COUNT 2`, `TYPE SU27` | combien d'avions dans l'écho, et de quel type, selon vous |
| `?` | montre tous ces mots |

Ces mots restent anglais dans l'interface française : `C` pour *cleared*, `H` pour *heading*, `S` pour *speed*, `SI` pour *straight in*.

Les quatre cases **Niveau**, **Cap**, **Vitesse** et **Direct** du panneau **Vol** font la même chose.

Un ordre appartient au moment où vous l'avez donné. Si vous reculez dans le temps, il n'est pas encore donné ; il revient quand l'enregistrement repasse par là. Ctrl+Z annule votre dernier ordre, Ctrl+Y le redonne. Les ordres donnés sur une même ligne vont ensemble.

Pour dire ce qu'est un écho, faites un clic droit sur son symbole. **Identifier…** permet aussi de lui donner un nom, une note ou un plan de vol. Déclaré hostile, `P4014` devient `H4014` ; la ligne de commande le connaît sous les deux noms.

**Les outils**, à gauche : M mesure une distance et un relèvement (Maj en garde plusieurs), P montre à quelle distance deux vols vont se croiser (cliquez les deux), H trace un cercle de 5 NM autour du vol cliqué, S revient à la flèche. Échap efface les mesures.

**La radio** d'une mission en direct est celle de SRS (SimpleRadio Standalone). **Fichier > Radio…** demande l'adresse du serveur SRS, le mot de passe de son External AWACS Mode et vos fréquences.
- **Plusieurs positions** : une ligne par fréquence, dix au plus, avec son nom (« Tour Incirlik ») et son volume. **Fréquences et son…**, en bas du panneau Radio, les change sans se déconnecter. Les six points à gauche d'une ligne la déplacent, à la souris ou avec les flèches.
- **Fréquences des aéroports** : si DCS est installé sur cet ordinateur, la liste sous vos lignes propose celles de l'aéroport principal, puis de tous ceux de la carte, du plus proche au plus lointain. Un clic les ajoute.
- **Micro et écouteurs** : choisissez les appareils et leur volume au même endroit. **Maintenir pour s'entendre** renvoie votre voix sans rien envoyer aux pilotes.
- **RX** : écouter une fréquence. **TX** : ne parler que sur elle ; Ctrl+clic l’ajoute aux autres, ou l’enlève.
- Pour parler, maintenez la ligne du micro avec la souris. Sous Windows, une touche fait pareil : **Ctrl droite** au départ, quand la fenêtre de WaveCtrl est active. Une case permet de s'en servir aussi depuis DCS.
- Qui parle est nommé si le serveur l'autorise et s'il est de votre camp ; son avion s'allume sur le radar, si un radar le voit.
- Le transpondeur des pilotes qui sont sur SRS répond à vos radars : leur code et leur altitude apparaissent. Les avions de l'IA n'en ont pas.
- Pour vous entendre vous-même, parlez sur 247.200 : les serveurs SRS renvoient votre voix sur cette fréquence d'essai, sauf réglage contraire.

**La radio** de l'entraînement est factice : les pilotes s'allument quand ils collationnent vos ordres, mais il n'y a pas de son, et votre voix ne part nulle part.

## Les procédures de votre groupe

Un fichier peut ajouter à la carte ce que votre groupe a décidé : ses points (FLEX, APEX…) avec leur altitude, ses trajets, son circuit et ses canaux radio. **Fichier > Préférences… > Procédures locales > Choisir…**. Les points servent aussi pour les directs et la recherche, et les canaux sont proposés en premier dans **Radio…**. Le format est dans [FORMATS.md](FORMATS.md#local-procedures).

Le panneau **Secteurs**, à droite, dessine l'espace aérien du théâtre : approches et régions de contrôle partout, et au Nevada classe B, zones réglementées, altitudes minimales et, si DCS et sa carte sont sur cet ordinateur, les zones de tir du NTTR. **+** ajoute les vôtres, en fichiers GeoJSON ([format](FORMATS.md#maps)). L'œil cache un calque, et les six points le déplacent : le premier de la liste est au-dessus des autres. Le menu Calques garde un interrupteur et une luminosité pour tous.

## Le sol de l'aéroport

La touche **Fin** montre de près l'aéroport le plus proche du centre de l'écran ; Home revient en arrière. En zoomant à la molette, on y arrive aussi.

Si DCS est installé sur ce PC, avec la carte, vous voyez le vrai sol de DCS : tarmacs, axes des taxiways, lignes et numéros des parkings, marques de la piste. Sans DCS, il reste la piste en service.

**Calques manquants**, en jaune après les menus, prévient qu'il manque quelque chose à la carte : DCS ou sa carte n'a pas été trouvé, ou une de vos cartes a été déplacée. Cliquez dessus pour voir ce qui manque et quoi faire. **Choisir le dossier de DCS…** sert pour un DCS installé sur un autre disque, ou pour un Mac ou un Linux qui peut ouvrir ce dossier. DCS n'a pas besoin d'être lancé. Tout le reste fonctionne sans lui.

Le radar sol montre les avions des aéroports de votre camp : un carré, un trait vers l'avant, des points derrière. Le nombre est la vitesse en nœuds. L'indicatif ou le code ne s'écrit que si le transpondeur répond. Un aéroport est à vous si les premiers avions garés là étaient de votre camp. Un avion au sol ne se sélectionne pas encore.

**Piste occupée.** La piste s'entoure de jaune quand un avion est dessus. Si un autre va s'y poser dans les 40 secondes, elle passe au rouge et un cadre vous dit lequel. Un avion qui décolle ou qui roule vite vers l'autre bout ne compte pas.

**Radar > Sol de l'aéroport** cache tout cela ou change sa luminosité.

## Conflits et urgences

![Un conflit annoncé dans 1 min 23 s](progress/conflict.png)

Un cadre rouge prévient quand un vol que vous avez pris en charge va passer à moins de 5 NM et 1 000 ft d'un autre dans les deux minutes. Deux vols sur la même finale ont droit à 2,5 NM. **Acquitter** (F8) ferme le cadre ; les deux avions restent rouges tant que le danger dure. Il n'y a pas d'alerte pour un avion dont l'altitude est inconnue. Dans les autres vues, un signe rouge près des onglets dit qu'il y en a une : cliquez-le pour aller voir.

Les codes transpondeur 7500 (détournement), 7600 (panne radio) et 7700 (détresse) ont aussi leur cadre. L'avion garde son indicatif. Cliquez le titre d'un cadre, ou passez par **Affichage > Alertes**, pour la liste de toutes les alertes, codes en double compris.

## Amener un avion jusqu'à la piste

![HAWG41 en finale](progress/approach.png)

**Approche** (F4) suit le vol choisi, sinon le premier à se poser. En haut, le plan de descente vu de côté ; en bas, l'axe de piste vu de dessus. Les tirets sont les limites. La molette change la distance affichée.

**Séquence** dit qui se pose après qui. **Espacement en finale** prévient quand deux avions se rapprochent trop, et donne la vitesse à demander. Tout se change dans **Réglages**, sauf le vent.

### Le break

![COLT21 en vent arrière après son break](progress/overhead-break.png)

Les avions militaires arrivent souvent dans l'axe de la piste à 1 500 ft, virent serré au-dessus d'elle (le break), repartent le long de la piste (vent arrière), puis tournent pour se poser. Annoncez-le avec `BL` ou `BR`, avec **Arrive** dans le panneau Vol, ou dans les Réglages d'Approche. Un break que personne n'a annoncé est reconnu aussi.

Approche montre alors le circuit vu de dessus et l'altitude à tenir. Si quelqu'un d'autre est en finale, la bande du bas dit comment faire de la place : attendre à l'initial, allonger la vent arrière, remettre les gaz… Sur l'écran de Contrôle, le circuit est un ovale en tirets.

## Ce que vos radars couvrent

![La couverture à 3 000 ft](progress/coverage.png)

**Couverture** (F3) trace jusqu'où chaque radar voit, à l'altitude du curseur. Cochez les radars qui vous intéressent. Cliquez un endroit de la carte : le programme dit à partir de quelle altitude on y est vu, par quel radar, et dessine la montagne qui cache le reste. C'est le moyen de savoir par où quelqu'un pourrait arriver sans être vu.

**Chance d'être vu** remplace les bords par des nuances, pour un radar et une taille d'appareil, du drone à l'avion de ligne : combien de fois on le trouve à chaque tour d'antenne.

**Vidéo brute** (R, ou le menu **Radar**) met sous le trafic ce que l'antenne entend avant tout tri : montagnes, mer, bruit, et les avions au milieu, dessinés un peu plus gros et plus clairs qu'ils ne sont. **Filtré**, c'est la même après que le radar a retiré ce qui ne bouge pas.

## Débriefing

![Deux hélicoptères qu'aucun radar n'a vus](progress/debrief.png)

**Débriefing** (F5) montre la vérité : en violet, les appareils qu'aucun radar n'a vus, avec la raison pour chaque radar. Ne l'ouvrez pas pendant que vous jouez si vous voulez garder la surprise.

Pour l'appareil choisi, **Pourquoi** dit ce qui a manqué à chaque radar, en décibels (3 dB, c'est le double), et ce qui s'est passé pendant ses quinze derniers tours.

**Montrer** choisit entre ce que vous avez vu, ce qu'aucun radar n'a vu, et les deux. **Ce que vous avez fait** liste tous les ordres : cliquez-en un pour revenir à ce moment. La frise du bas porte les conflits, la radio, les ordres et les radars perdus.

**Fichier > Enregistrer l'exercice sous…** écrit les plans de vol et tous vos ordres dans un fichier. Posé à côté d'une copie de l'enregistrement, sous le même nom, il se donne à quelqu'un d'autre.

## À l'intérieur d'un radar
**L'inspecteur** (I, ou le menu **Radar**) ouvre un radar et montre comment il fonctionne, sur la mission que vous regardez. Échap revient en arrière.
- **L'onde le long du faisceau** : une coupe de l'air, de l'antenne au bout de sa portée. Clair veut dire fort. Les rayures viennent du sol, qui fait miroir ; derrière une crête l'onde se courbe un peu vers le bas, puis c'est le noir.
- **Ce qui revient** : un tour d'antenne, brut ou filtré.
- **Signal et seuil** : ce que le radar entend dans une direction. Ce qui dépasse le seuil est une détection.
- À droite, le radar, et le compte d'un écho : ce qui est parti, ce qui s'est perdu en route, ce qui reste au-dessus du bruit.

Tirez le relèvement dans l'image ronde pour regarder ailleurs. Pendant une mission en direct, il n'y a que ce que vos radars ont vu ; le reste attend le Débriefing. Dans une session avec d'autres contrôleurs, il n'y a ni inspecteur ni vidéo brute : seul le trafic est partagé.

## L'arranger à votre goût

**Étiquettes** (F2) change tout dans une étiquette : tirez un champ pour le déplacer, tirez-le dehors pour l'enlever, cliquez un nom de la liste pour l'ajouter. À droite : quand le champ s'affiche, ses couleurs, ce que fait chaque bouton de la souris. Un profil intégré ne change jamais : votre première modification en fait une copie, que Ctrl+S enregistre. Quatre profils sont intégrés : Nuit, Eurocontrol, Terminal américain, Défense aérienne.

**Défense aérienne** dit ce qu'un avion *est*, au lieu de qui le contrôle. L'indicatif d'un vol pris en charge y est blanc.

![Le profil Défense aérienne](progress/air-defence.png)

| Forme au-dessus du symbole | Couleur | Identité |
|---|---|---|
| rien | gris clair | en attente : personne n'a encore regardé |
| crochet carré ouvert vers le bas | jaune pâle | inconnu : quelqu'un a regardé, et rien ne dit qui c'est |
| demi-cercle, coupé ou entier | bleu | ami présumé, ami |
| barre | vert | neutre |
| pointe de flèche, coupée ou entière | orange | suspect, hostile. Un rouge existe dans la vue Étiquettes |

Le programme seul ne dit jamais plus qu'« ami ». Suspect et hostile, c'est toujours votre parole.

**Le reste.** Le menu **Radar** allume et éteint les calques de la carte et règle leur luminosité. **Fichier > Préférences…** contient la langue, la taille de l'interface, la longueur des vecteurs vitesse, le nord magnétique, des couleurs pour les yeux daltoniens. Un panneau se replie d'un clic sur son titre, se déplace en tirant ce titre, et peut partir sur un autre écran. **Affichage > Panneaux** ramène celui que vous avez fermé ; ceux qui n'ont rien à dire de votre enregistrement y sont gris.

**Radar > Radars** marque l'emplacement de vos radars. **Préférences > Les pistes bougent** choisit entre des pistes continues et des pistes qui sautent à chaque tour d'antenne, comme sur un vrai écran. Dans Étiquettes, le **…** du panneau Profil écrit un profil dans un fichier pour quelqu'un d'autre, ou ajoute celui qu'on vous a donné.

## Plugins

Un plugin ajoute à WaveCtrl des panneaux, des outils, des alertes, des champs d'étiquette ou des mots de la ligne de commande. C'est un seul fichier `.wasm`. **Outils > Plugins… > Ajouter un plugin…** le prend, puis **Allumer** le lance : lisez d'abord, en jaune, ce qu'il demande : parler à un site, lever des alertes, donner des ordres en votre nom. Ctrl+Z reprend ses ordres comme les vôtres. Un plugin voit ce que vous voyez, jamais ce que vos radars ne voient pas ; il ne peut pas toucher à vos fichiers, et s'il échoue, il est arrêté et le radar continue. Quatre de leurs panneaux au plus s'affichent à la fois, dans Contrôle et dans Approche. Ils se déplacent, se ferment et partent sur un autre écran comme les autres.

Ses outils sont dans la barre à gauche du radar, ses champs dans la vue Étiquettes, ses mots dans la liste que `?` ouvre.

Quatre viennent avec le code source. `closest-pairs` donne les avions les plus proches les uns des autres. `intercept-line` est un outil : cliquez un chasseur, puis sa cible, et lisez le cap, la distance et le temps pour la rejoindre ; clic droit pour recommencer. `altitude-watch` prévient quand un vol quitte le niveau que vous lui avez donné, et un clic l'autorise là où il est ; `BUST 400` dans la ligne de commande prévient à 400 pieds. `tower-conditions` est l'écran d'une ancienne tour militaire. Sur celui-ci, un clic sur un vent, le calage, le plafond ou la visibilité ouvre une boîte de dialogue pour le régler ; un clic sur une piste, un circuit, les départs ou un équipement le fait changer d'état ; les flèches changent la lettre de l'ATIS, et **Runway**, en haut, suit le radar ou choisit un sens. Comment les compiler, et écrire le vôtre : [WRITING_PLUGINS.md](WRITING_PLUGINS.md) (en anglais).

## Vues et touches

Une vue enregistrée garde l'endroit, le zoom, la rotation et les calques. Ctrl+1 à Ctrl+9 en enregistrent une, 1 à 9 y retournent, dans Contrôle et Débriefing. Sur un clavier français, pas besoin de Maj. Pour réduire l'interface, Ctrl et moins ne marche alors que sur le pavé numérique.

Sur un Mac, Ctrl est la touche Commande. Ctrl+F trouve un vol, un point, un radar ou n'importe quelle commande par son nom.

| Touches | |
|---|---|
| F1, F2, F3, F4, F5 | Contrôle, Étiquettes, Couverture, Approche, Débriefing |
| Espace | lecture ou pause |
| `.` et `,` | plus vite, moins vite (jusqu'à 32 fois) |
| Flèches gauche et droite | reculer, avancer de 30 secondes |
| Entrée | ligne de commande |
| Ctrl+F ou Ctrl+Maj+P | rechercher |
| F6, F7, F8 | prendre en charge, transférer, acquitter |
| Ctrl+Z, Ctrl+Y | annuler le dernier ordre, le redonner |
| V, L | vecteurs vitesse, filtre de niveaux |
| R, I | vidéo brute, inspecteur de radar |
| S, M, P, H | sélectionner, distance et relèvement, séparation minimale, cercle de séparation |
| `+` et `-`, Home (↖) | zoomer, centrer sur votre position |
| Fin | l'aéroport de près |
| Ctrl+gauche, Ctrl+droite, Ctrl+Home | tourner la carte, nord en haut |
| Ctrl et `+`, `-`, `0` | taille de l'interface : plus grande, plus petite, habituelle |
| F11 | masquer les panneaux |
| Ctrl+O, Ctrl+S, Ctrl+Q | ouvrir un enregistrement, enregistrer le profil d'étiquettes, quitter |

**Aide > Raccourcis clavier…** les montre toutes, et dit où va le fichier qui [les change](FORMATS.md#keymaptxt).

## Vos fichiers

| | Windows | macOS | Linux |
|---|---|---|---|
| Vos fichiers | `%APPDATA%\wavectrl\data` | `~/Library/Application Support/wavectrl` | `~/.local/share/wavectrl` |
| `keymap.txt` | `%APPDATA%\wavectrl` | le même dossier | `~/.config/wavectrl` |

Dans le premier dossier : `app.ron` (préférences, vues enregistrées, fenêtre), `profiles.ron` (vos étiquettes), `sessions` (ce que vous avez fait sur chaque enregistrement). Vos enregistrements ne sont jamais modifiés.

## Questions

**L'écran est vide.** L'enregistrement n'a pas de radar bleu que le programme connaît. Dans un enregistrement, vous êtes toujours dans le camp bleu.

**Tous les avions sont des `P` avec un numéro.** C'est normal pour un enregistrement DCS : voir [plus haut](#ouvrir-un-de-vos-vols).

**L'altitude est `---`.** Aucun radar qui voit cet avion ne mesure l'altitude, et il n'a pas de transpondeur.

**Un numéro a changé.** L'avion a été perdu plus d'une minute, puis retrouvé. Rien ne dit au radar que c'est le même.

**Mes ordres ont disparu.** Vous êtes revenu avant le moment où vous les aviez donnés.

**Tirer un avion déplace la carte.** Prenez-le d'abord en charge (F6).

**Un panneau ou une fenêtre a disparu.** F11 remontre les panneaux, et **Affichage > Panneaux** ramène celui que vous avez fermé. Les fenêtres posées sur l'écran radar (Arrivées dans le secteur, Finale vue de côté, Alertes) sont dans le menu **Affichage**.

**Les radars sont-ils ceux de DCS ?** Non. Ils sont plus proches des vrais : DCS décide avec des règles simples, WaveCtrl calcule l'onde. Portées, puissances et faisceaux ont été publiés pour beaucoup de ces radars, et sont supposés pour d'autres ; les échos des avions sont calculés à partir de formes simples. Rien n'a encore été comparé avec DCS. [RADAR_ENGINE.md](RADAR_ENGINE.md) explique le calcul, et [radar/](radar) dit d'où vient chaque nombre (en anglais).

**Quelque chose ne va pas.** **Signaler un problème**, sur la carte d'accueil (**Aide > Carte d'accueil**). Joignez l'enregistrement si vous pouvez.

## Ce qui n'est pas encore fait

Tout ceci demande DCS, et viendra plus tard : se relier à DCS lui-même, demander à DCS ce que ses radars détectent, comparer avec lui au débriefing.
