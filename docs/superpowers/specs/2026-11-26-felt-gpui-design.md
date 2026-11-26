# Le style Felt dans l'app GPUI

## Pourquoi

L'utilisateur a lancé `dysflow-app` sur Mac : « ce n'est pas le même style ».
L'app GPUI (projet 2, `app/`) a reçu une identité inventée (crème, ambre,
règle bleue), alors que l'app Mac livrée a un style validé, « Felt »
(15 oct. 2026). Les deux apps doivent se ressembler : c'est la même app,
sur trois systèmes.

## Ce qui est décidé (par l'utilisateur, 2026-11-26)

- **Tout Felt, sauf le mode mini.** Dans cette passe :
  1. la palette Felt (papier, nuit) et le thème contrasté (noir, blanc,
     `#FFE600`) quand le système demande plus de contraste ;
  2. la vue de lecture : bande citron sous la ligne lue, pastille qui glisse
     de mot en mot et se remplit avec la voix, déjà-lu atténué, encre du mot
     lu, mise en page du texte (espaces entre paragraphes, puces, retraits,
     interligne) ;
  3. le cadre : fenêtre sans barre de titre visible, panneau arrondi,
     en-tête du Mac (logo, fil d'Ariane, actions titrées, recherche dans
     l'en-tête) ;
  4. la barre de lecture du mode moyen ;
  5. les composants sans bord de `Kit.swift` et les réglages en cartes ;
  6. les écrans secondaires (recherche, sommaire, aide, éditeur, états).
- **Hors de cette passe :** le mode mini, la fenêtre flottante qui n'active
  pas l'app (NSPanel), et tout ce qui était déjà hors V1.
- **Police de l'interface : celle du système.** SF Pro sur Mac, Segoe UI
  sous Windows, la police du bureau sous Linux. Le texte lu garde les polices
  de lecture (`ReadingFont.swift`).

## La référence

- **Le code Swift fait foi, pas les anciennes specs.** Les specs du
  2026-10-05 et du 2026-10-08 décrivent des directions abandonnées (crème
  « Papier », puis « encre calme » sans pastille). Felt est dans
  `macos/Sources/Style/Theme.swift`, `Kit.swift`, `ReadingFont.swift`,
  `macos/Sources/Reading/` et `macos/Sources/Panel/`.
- **L'inventaire des écarts** (valeurs exactes, file:line des deux côtés) :
  `docs/superpowers/specs/2026-11-26-felt-gpui-ecart.md`.

## Contraintes

- Toutes celles de `2026-11-24-interface-gpui-design.md` restent : tout en
  Rust, l'interface ne bloque jamais, tout au clavier, chaînes par `tr!`,
  contrastes WCAG 2 (texte ≥ 4,5:1, focus et sélection ≥ 3:1), tests sans
  fenêtre, sans son ni focus. Le comportement (clavier, Échap, éditeur, F6,
  position) ne change pas : seule l'apparence change.
- Le thème contrasté et « réduire les animations » se lisent sur chaque
  système ; GPUI ne les fournit pas (voir « Limites de GPUI » dans
  l'inventaire). Avec « réduire les animations », la pastille et la bande
  sautent sans glisser, comme sur Mac.
- Les icônes restent Lucide (gpui-kit-assets), plus les quelques SVG pleins
  qui manquent (lecture, pause, phrase précédente, suivante), sous une
  licence compatible.
- Un seul point fort par écran : le texte et son mot en cours.

## Approches

1. **Porter Felt valeur par valeur** depuis le Swift (retenue) : mêmes
   couleurs, tailles, rayons, durées et courbes, transposés dans les rôles de
   GPUI et de gpui-component. Le résultat se compare au Mac à l'œil.
2. Garder la structure GPUI et seulement changer la palette : écartée, les
   écarts les plus visibles (pastille, bande, cadre, barre) resteraient.
3. Réécrire les composants sans gpui-component : écartée, trop coûteux ;
   on repeint les siens par son thème, et on écrit à la main seulement ce
   qu'il n'a pas.

## Ce qui reste au constructeur

- Le découpage en tâches, dans l'ordre de ce qui se voit le plus.
- La façon d'animer (`request_animation_frame`, courbe cubic-bezier écrite
  à la main).
- La lecture de « contraste » et « réduire les animations » par système.
- La vérification à l'œil se fait par l'utilisateur, qui lance l'app ;
  jamais un agent.
