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
}
