use std::collections::HashMap;

use ruma_html::NodeRef;

const MAX_BLOCKS: usize = 32;

#[derive(Clone, Debug, Default)]
pub(crate) enum CodeColors {
    #[default]
    Live,
    Off,
    Given(std::sync::Arc<HashMap<(String, String), String>>),
}

impl CodeColors {
    /// Must run on the GTK thread.
    pub(crate) fn of(blocks: Vec<(String, String)>, look: super::Look) -> Self {
        let colored = blocks
            .into_iter()
            .filter_map(|(language, code)| {
                let markup = super::color_block(&language, &code, look)?;
                Some(((language, code), markup))
            })
            .collect();
        Self::Given(std::sync::Arc::new(colored))
    }
}

pub(crate) fn blocks_of(html: &str) -> Vec<(String, String)> {
    let parsed = crate::support::html::parse(html);
    parsed.sanitize();
    let mut blocks = Vec::new();
    for child in parsed.children() {
        collect(&child, &mut blocks);
    }
    blocks
}

fn collect(node: &NodeRef, blocks: &mut Vec<(String, String)>) {
    if blocks.len() >= MAX_BLOCKS {
        return;
    }
    let is_pre = node
        .as_element()
        .is_some_and(|element| element.name.local.as_ref() == "pre");
    if is_pre {
        if let Some((code, language)) = super::fenced_code(node) {
            if super::super::syntax::within_cap(&code)
                && !blocks.iter().any(|(l, c)| *l == language && *c == code)
            {
                blocks.push((language, code));
            }
        }
        return;
    }
    for child in node.children() {
        collect(&child, blocks);
    }
}
