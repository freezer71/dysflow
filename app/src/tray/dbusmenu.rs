//! La forme du menu en dbusmenu (`com.canonical.dbusmenu`), sans zbus : la
//! tâche de l'hôte Linux la convertit en variantes D-Bus.

use super::{item_id, TrayItem};

#[derive(Debug, Clone, PartialEq)]
pub enum Prop {
    Str(String),
    Bool(bool),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub id: i32,
    pub props: Vec<(&'static str, Prop)>,
    pub children: Vec<Node>,
}

/// La racine (id 0), puis un nœud par ligne, d'id `item_id(rang)`.
pub fn layout(items: &[TrayItem]) -> Node {
    Node {
        id: 0,
        props: vec![("children-display", Prop::Str("submenu".into()))],
        children: items
            .iter()
            .enumerate()
            .map(|(i, item)| Node {
                id: item_id(i),
                props: match item {
                    TrayItem::Action {
                        label: text,
                        enabled,
                        ..
                    } => vec![
                        ("label", Prop::Str(label(text))),
                        ("enabled", Prop::Bool(*enabled)),
                    ],
                    TrayItem::Separator => vec![("type", Prop::Str("separator".into()))],
                },
                children: Vec::new(),
            })
            .collect(),
    }
}

/// `_` marque une touche d'accès en dbusmenu : le doubler le laisse tel quel.
pub fn label(text: &str) -> String {
    text.replace('_', "__")
}

/// Le nœud `id` de l'arbre, ou `None` pour un id inconnu.
pub fn find(root: &Node, id: i32) -> Option<&Node> {
    if root.id == id {
        return Some(root);
    }
    root.children.iter().find_map(|child| find(child, id))
}

/// Ce que `GetLayout` rend d'un nœud : ses enfants sur `depth` niveaux (un
/// nombre négatif les garde tous, 0 aucun), et les seules propriétés de
/// `names` (toutes si la liste est vide).
pub fn trimmed(node: &Node, depth: i32, names: &[String]) -> Node {
    Node {
        id: node.id,
        props: node
            .props
            .iter()
            .filter(|(name, _)| names.is_empty() || names.iter().any(|n| n == name))
            .cloned()
            .collect(),
        children: if depth == 0 {
            Vec::new()
        } else {
            let below = if depth < 0 { depth } else { depth - 1 };
            node.children
                .iter()
                .map(|child| trimmed(child, below, names))
                .collect()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tray::menu;
    use dysflow::i18n::{with_ui_lang, UiLang};

    #[test]
    fn the_layout_follows_the_menu() {
        let root = with_ui_lang(UiLang::Fr, || layout(&menu(false, false)));
        assert_eq!(root.id, 0);
        assert!(root
            .props
            .contains(&("children-display", Prop::Str("submenu".into()))));
        assert_eq!(
            root.children.iter().map(|n| n.id).collect::<Vec<_>>(),
            [1, 2, 3, 4, 5, 6]
        );
        assert!(root.children[1]
            .props
            .contains(&("enabled", Prop::Bool(false))));
        assert!(root.children[3]
            .props
            .contains(&("type", Prop::Str("separator".into()))));
        assert!(root.children[0]
            .props
            .contains(&("label", Prop::Str("Afficher le lecteur".into()))));
        assert_eq!(label("a_b"), "a__b");
    }

    #[test]
    fn get_layout_trims_depth_and_properties() {
        let root = with_ui_lang(UiLang::En, || layout(&menu(true, true)));
        assert_eq!(find(&root, 0).map(|n| n.id), Some(0));
        assert_eq!(find(&root, 6).map(|n| n.id), Some(6));
        assert!(find(&root, 7).is_none());

        assert_eq!(trimmed(&root, -1, &[]), root, "tout l'arbre");
        assert_eq!(
            trimmed(&root, 1, &[]),
            root,
            "les lignes n'ont pas d'enfants"
        );
        let alone = trimmed(&root, 0, &[]);
        assert!(alone.children.is_empty());
        assert_eq!(alone.props, root.props);

        let labels = trimmed(&root, -1, &["label".to_string()]);
        assert!(labels.props.is_empty(), "la racine n'a pas de label");
        assert_eq!(
            labels.children[0].props,
            [("label", Prop::Str("Show Reader".into()))]
        );
        assert!(labels.children[3].props.is_empty(), "séparateur");

        let line = trimmed(find(&root, 2).unwrap(), -1, &[]);
        assert_eq!(line, root.children[1]);
        assert_eq!(trimmed(&root, i32::MIN, &[]), root, "pas de débordement");
    }
}
