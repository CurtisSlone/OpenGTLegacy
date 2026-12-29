//! A record's derived tree (`ovol::format::tree`, which `#[derive(Codec)]` gives every record type) as the fields
//! panel's own tree ([`engine_ui::fields::Node`]). The two have the same shape; the panel does not know the
//! content store, so the screens hand it this copy.

use engine_ui::fields::{Field, Node};
use ovol::format::tree as record;

/// `node` as the panel's tree.
pub fn node(node: &record::Node) -> Node {
    match node {
        record::Node::Scalar(s) => Node::Scalar(s.clone()),
        record::Node::Missing => Node::Missing,
        record::Node::Fields(fs) => Node::Fields(fields(fs)),
        record::Node::Variant(v, fs) => Node::Variant(v.clone(), fields(fs)),
        record::Node::List(items) => Node::List(items.iter().map(self::node).collect()),
        record::Node::Numbers { ty, len, preview } => Node::Numbers {
            ty: (*ty).to_string(),
            len: *len,
            preview: preview.clone(),
        },
    }
}

fn fields(fs: &[record::Field]) -> Vec<Field> {
    fs.iter()
        .map(|f| Field {
            name: f.name.clone(),
            ty: f.ty.clone(),
            node: node(&f.node),
        })
        .collect()
}

#[cfg(test)]
mod tests;
