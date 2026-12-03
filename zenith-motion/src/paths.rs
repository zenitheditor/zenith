//! Page-space path geometry for motion: `follow` paths and shape morphs.
//!
//! Path anchors are local to their parent container. [`page_path_geometry`]
//! shifts a path so its shape lands where the page compile drew it.

use std::collections::BTreeMap;

use zenith_core::{Node, PathAnchor as AstPathAnchor, PathNode, dim_to_px};
use zenith_geometry::{CompoundPathGeometry, PathAnchor as GeomPathAnchor, PathGeometry, Point2};

use crate::morph::BoxBounds;

/// Every `path` node in `nodes` by id, descending into groups and frames.
pub fn collect_page_paths(nodes: &[Node]) -> BTreeMap<&str, &PathNode> {
    let mut out = BTreeMap::new();
    collect_paths_rec(nodes, &mut out);
    out
}

fn collect_paths_rec<'a>(nodes: &'a [Node], out: &mut BTreeMap<&'a str, &'a PathNode>) {
    for node in nodes {
        match node {
            Node::Path(p) => {
                out.insert(p.id.as_str(), p);
            }
            Node::Group(g) => collect_paths_rec(&g.children, out),
            Node::Frame(f) => collect_paths_rec(&f.children, out),
            Node::Rect(_)
            | Node::Ellipse(_)
            | Node::Line(_)
            | Node::Polygon(_)
            | Node::Polyline(_)
            | Node::Shape(_)
            | Node::Text(_)
            | Node::Code(_)
            | Node::Image(_)
            | Node::Chart(_)
            | Node::Table(_)
            | Node::Connector(_)
            | Node::Instance(_)
            | Node::Field(_)
            | Node::Footnote(_)
            | Node::Toc(_)
            | Node::Pattern(_)
            | Node::Mesh(_)
            | Node::Light(_)
            | Node::Unknown(_) => {}
        }
    }
}

/// The geometry of `path` in page space.
///
/// Path anchors are local to the parent container, so a path inside a frame
/// or group sits away from its anchors in the rendered scene. The shape is
/// shifted so its bounds center lands on its compiled box center from
/// `boxes`. Stroke widens the box evenly on both sides, so the centers match.
/// Without a box the local geometry is returned.
pub fn page_path_geometry(
    path: &PathNode,
    boxes: Option<&BTreeMap<String, BoxBounds>>,
) -> Option<CompoundPathGeometry> {
    let local = path_geometry_at(path, (0.0, 0.0))?;
    let Some(b) = boxes.and_then(|map| map.get(&path.id)) else {
        return Some(local);
    };
    let Ok(Some(lb)) = local.bounds() else {
        return Some(local);
    };
    let dx = (b.x + 0.5 * b.w) - 0.5 * (lb.min_x + lb.max_x);
    let dy = (b.y + 0.5 * b.h) - 0.5 * (lb.min_y + lb.max_y);
    if dx.abs() < 1e-9 && dy.abs() < 1e-9 {
        return Some(local);
    }
    path_geometry_at(path, (dx, dy))
}

/// The geometry of `path`, every point shifted by `offset`.
fn path_geometry_at(path: &PathNode, offset: (f64, f64)) -> Option<CompoundPathGeometry> {
    let mut contours = Vec::new();
    if !path.anchors.is_empty()
        && let Some(pg) = anchors_to_geom(&path.anchors, path.closed.unwrap_or(false), offset)
    {
        contours.push(pg);
    }
    for sub in &path.subpaths {
        if let Some(pg) = anchors_to_geom(&sub.anchors, sub.closed.unwrap_or(false), offset) {
            contours.push(pg);
        }
    }
    if contours.is_empty() {
        None
    } else {
        Some(CompoundPathGeometry::new(contours))
    }
}

fn anchors_to_geom(
    anchors: &[AstPathAnchor],
    closed: bool,
    (ox, oy): (f64, f64),
) -> Option<PathGeometry> {
    let px = |d: &zenith_core::Dimension| dim_to_px(d.value, &d.unit);
    let point = |x: f64, y: f64| Point2::new(x + ox, y + oy);
    let mut out = Vec::with_capacity(anchors.len());
    for a in anchors {
        let pt = point(px(a.x.as_ref()?)?, px(a.y.as_ref()?)?).ok()?;
        let in_h = match (&a.in_x, &a.in_y) {
            (Some(ix), Some(iy)) => point(px(ix)?, px(iy)?).ok(),
            _ => None,
        };
        let out_h = match (&a.out_x, &a.out_y) {
            (Some(hx), Some(hy)) => point(px(hx)?, px(hy)?).ok(),
            _ => None,
        };
        out.push(GeomPathAnchor::new(pt, in_h, out_h).ok()?);
    }
    PathGeometry::new(out, closed).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use zenith_core::parse::{KdlAdapter, KdlSource};

    const DOC: &str = r##"zenith version=1 {
  tokens format="zenith-token-v1" {}
  styles {}
  document id="d" {
    page id="p" w=(px)400 h=(px)400 {
      frame id="f" x=(px)100 y=(px)120 w=(px)200 h=(px)200 {
        path id="tri" closed=#true {
          anchor x=(px)0 y=(px)0
          anchor x=(px)50 y=(px)0
          anchor x=(px)50 y=(px)40
        }
      }
    }
  }
}
"##;

    #[test]
    fn nested_path_geometry_lands_on_its_compiled_box() {
        let doc = KdlAdapter.parse(DOC.as_bytes()).expect("parse");
        let page = doc.body.pages.first().expect("page");
        let paths = collect_page_paths(&page.children);
        let tri = *paths.get("tri").expect("tri");
        let mut boxes = BTreeMap::new();
        boxes.insert(
            "tri".to_owned(),
            BoxBounds {
                x: 98.0,
                y: 118.0,
                w: 54.0,
                h: 44.0,
            },
        );
        let geom = page_path_geometry(tri, Some(&boxes)).expect("geometry");
        let b = geom.bounds().expect("bounds").expect("non-empty");
        assert!((b.min_x - 100.0).abs() < 1e-9, "{b:?}");
        assert!((b.min_y - 120.0).abs() < 1e-9, "{b:?}");
        assert!((b.max_x - 150.0).abs() < 1e-9, "{b:?}");

        let local = page_path_geometry(tri, None).expect("local");
        let lb = local.bounds().expect("bounds").expect("non-empty");
        assert!(lb.min_x.abs() < 1e-9, "{lb:?}");
    }
}
