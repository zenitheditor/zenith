/// Return a minimal single-op JSON object example for a named op, or `None`
/// if the op name is not recognised.
///
/// The returned string is valid JSON and includes the `"op"` tag field.
pub fn op_example(name: &str) -> Option<&'static str> {
    match name {
        "set_text_align" => Some(r#"{"op":"set_text_align","node":"text.hello","align":"center"}"#),
        "move_forward" => Some(r#"{"op":"move_forward","node":"hero"}"#),
        "move_backward" => Some(r#"{"op":"move_backward","node":"hero"}"#),
        "move_to_front" => Some(r#"{"op":"move_to_front","node":"hero"}"#),
        "move_to_back" => Some(r#"{"op":"move_to_back","node":"hero"}"#),
        "set_fill" => Some(r#"{"op":"set_fill","node":"hero","fill":"color.brand"}"#),
        "set_fill_rule" => {
            Some(r#"{"op":"set_fill_rule","node":"path.logo","fill_rule":"evenodd"}"#)
        }
        "set_stroke" => Some(r#"{"op":"set_stroke","node":"box","stroke":"color.rule"}"#),
        "set_stroke_width" => {
            Some(r#"{"op":"set_stroke_width","node":"box","stroke_width":"size.stroke"}"#)
        }
        "set_node_token" => Some(
            r#"{"op":"set_node_token","node":"title","property":"font-size","token":"size.title"}"#,
        ),
        "set_span_data_ref" => {
            Some(r#"{"op":"set_span_data_ref","node":"title","span":0,"data_ref":"user.name"}"#)
        }
        "set_document_locale" => Some(r#"{"op":"set_document_locale","locale":"ar-SA"}"#),
        "set_span_format" => Some(
            r#"{"op":"set_span_format","node":"total","span":0,"format":"currency","locale":"en-MY"}"#,
        ),
        "set_span_link" => Some(
            r#"{"op":"set_span_link","node":"cta","span":0,"link_ref":"cta_url","link":"https://example.com"}"#,
        ),
        "set_span_text" => Some(r#"{"op":"set_span_text","node":"title","span":0,"text":"Hello"}"#),
        "set_visible" => Some(r#"{"op":"set_visible","node":"caption","visible":false}"#),
        "set_locked" => Some(r#"{"op":"set_locked","node":"bg","locked":true}"#),
        "set_geometry" => Some(r#"{"op":"set_geometry","node":"r","x":10,"w":200,"rotate":45}"#),
        "nudge_geometry" => Some(r#"{"op":"nudge_geometry","node":"r","dx":12,"dy":-4,"dw":20}"#),
        "set_anchor" => Some(
            r#"{"op":"set_anchor","node":"card.b","anchor_sibling":"card.a","anchor_edge":"below","anchor_gap":14}"#,
        ),
        "nudge_anchor_gap" => Some(r#"{"op":"nudge_anchor_gap","node":"card.b","dy":6}"#),
        "detach_anchor" => Some(r#"{"op":"detach_anchor","node":"card.b"}"#),
        "nudge_line_points" => {
            Some(r#"{"op":"nudge_line_points","node":"rule","dx1":10,"dy1":0,"dx2":10,"dy2":0}"#)
        }
        "set_points" => Some(
            r#"{"op":"set_points","node":"poly","points":[{"x":0,"y":0},{"x":100,"y":0},{"x":50,"y":80}]}"#,
        ),
        "set_path_anchors" => Some(
            r#"{"op":"set_path_anchors","node":"path.logo","anchors":[{"x":0,"y":0,"kind":"corner","out_x":40,"out_y":0},{"x":100,"y":0,"kind":"smooth","in_x":60,"in_y":0}]}"#,
        ),
        "set_path_anchor_kind" => Some(
            r#"{"op":"set_path_anchor_kind","node":"path.logo","anchor_index":1,"kind":"smooth"}"#,
        ),
        "remove_path_anchor" => {
            Some(r#"{"op":"remove_path_anchor","node":"path.logo","anchor_index":1}"#)
        }
        "insert_path_anchor" => {
            Some(r#"{"op":"insert_path_anchor","node":"path.logo","segment_index":0,"t":0.5}"#)
        }
        "insert_path_anchor_at_point" => Some(
            r#"{"op":"insert_path_anchor_at_point","node":"path.logo","x":50,"y":2,"tolerance":4}"#,
        ),
        "move_path_anchor" => {
            Some(r#"{"op":"move_path_anchor","node":"path.logo","anchor_index":1,"dx":10,"dy":-4}"#)
        }
        "move_path_handle" => Some(
            r#"{"op":"move_path_handle","node":"path.logo","anchor_index":1,"handle":"out","dx":10,"dy":-4}"#,
        ),
        "simplify_path_anchors" => {
            Some(r#"{"op":"simplify_path_anchors","node":"path.logo","tolerance":0.5}"#)
        }
        "transform_path_anchors" => Some(
            r#"{"op":"transform_path_anchors","node":"path.logo","transform":{"mode":"translate","dx":10,"dy":-4}}"#,
        ),
        "snap_path_anchors" => Some(
            r#"{"op":"snap_path_anchors","node":"path.logo","target":"path.guide","tolerance":4}"#,
        ),
        "make_path_symmetric" => Some(
            r#"{"op":"make_path_symmetric","node":"path.seed","id_prefix":"path.seed.sym.","count":4,"cx":100,"cy":100}"#,
        ),
        "path_boolean" => Some(
            r#"{"op":"path_boolean","node":"path.a","target":"path.b","new_id":"path.out","operation":"union","tolerance":0.5}"#,
        ),
        "add_node" => Some(
            r#"{"op":"add_node","parent":"page.main","source":"rect id=\"box\" x=(px)10 y=(px)10 w=(px)100 h=(px)80 fill=(token)\"color.accent\""}"#,
        ),
        "add_path" => Some(
            r#"{"op":"add_path","parent":"page.main","id":"path.logo","closed":true,"anchors":[{"x":0,"y":0,"kind":"corner"},{"x":100,"y":0,"kind":"smooth","in_x":80,"in_y":0},{"x":100,"y":80,"kind":"corner"}]}"#,
        ),
        "remove_node" => Some(r#"{"op":"remove_node","node":"old-rect"}"#),
        "set_opacity" => Some(r#"{"op":"set_opacity","node":"overlay","opacity":0.4}"#),
        "replace_text" => Some(
            r#"{"op":"replace_text","node":"label","spans":[{"text":"Hello"},{"text":" World","fill":"color.accent","italic":true}]}"#,
        ),
        "duplicate_node" => Some(r#"{"op":"duplicate_node","node":"box","new_id":"box-copy"}"#),
        "duplicate_page" => {
            Some(r#"{"op":"duplicate_page","page":"page.1","new_id":"page.2","id_suffix":".2"}"#)
        }
        "group" => Some(r#"{"op":"group","node_ids":["rect1","rect2"],"group_id":"grp-new"}"#),
        "ungroup" => Some(r#"{"op":"ungroup","group_id":"grp1"}"#),
        "reparent" => {
            Some(r#"{"op":"reparent","node":"rect1","new_parent":"grp1","position":{"at":"last"}}"#)
        }
        "align_nodes" => Some(
            r#"{"op":"align_nodes","node_ids":["a","b","caption"],"align":"left","anchor":"(px)120"}"#,
        ),
        "set_text_overflow" => {
            Some(r#"{"op":"set_text_overflow","node_id":"body","overflow":"visible"}"#)
        }
        "add_page" => {
            Some(r#"{"op":"add_page","id":"page.new","w":"(px)1800","h":"(px)1200","index":1}"#)
        }
        "delete_page" => Some(r#"{"op":"delete_page","page":"page.old"}"#),
        "reorder_pages" => Some(r#"{"op":"reorder_pages","order":["page.b","page.a","page.c"]}"#),
        "move_page" => {
            Some(r#"{"op":"move_page","page":"page.16","position":{"at":"after","id":"page.10"}}"#)
        }
        "swap_pages" => Some(r#"{"op":"swap_pages","a":"page.10","b":"page.16"}"#),
        "add_asset" => Some(
            r#"{"op":"add_asset","id":"asset.logo","kind":"image","src":"images/logo.png","sha256":"abc123","ai_model":"gpt-image-1","ai_provider":"openai"}"#,
        ),
        "set_asset" => Some(r#"{"op":"set_asset","node_id":"pic","asset_id":"asset.hero"}"#),
        "distribute_nodes" => {
            Some(r#"{"op":"distribute_nodes","node_ids":["p1","p2","p3"],"axis":"horizontal"}"#)
        }
        "create_token" => {
            Some(r##"{"op":"create_token","id":"color.brand","type":"color","value":"#e11d48"}"##)
        }
        "create_style" => Some(
            r#"{"op":"create_style","id":"cta.label","properties":{"font-family":"font.body","font-size":"size.body","fill":"color.primary.content"}}"#,
        ),
        "delete_style" => Some(r#"{"op":"delete_style","id":"cta.label"}"#),
        "create_master" => Some(r#"{"op":"create_master","id":"m.deck"}"#),
        "delete_master" => Some(r#"{"op":"delete_master","id":"m.deck"}"#),
        "set_page_master" => Some(r#"{"op":"set_page_master","page":"page.1","master":"m.deck"}"#),
        "update_token_value" => {
            Some(r##"{"op":"update_token_value","id":"color.brand","value":"#3b82f6"}"##)
        }
        "set_style_property" => Some(
            r#"{"op":"set_style_property","style_id":"heading","property":"font-family","value":"font.body"}"#,
        ),
        "set_text_direction" => {
            Some(r#"{"op":"set_text_direction","node":"label","direction":"rtl"}"#)
        }
        "find_replace_text" => {
            Some(r#"{"op":"find_replace_text","find":"Draft","replace":"Final"}"#)
        }
        "set_override" => Some(
            r#"{"op":"set_override","instance":"p1.c2","ref":"card.body","text":"New body","fill":"color.accent","visible":true}"#,
        ),
        "set_layout" => Some(
            r#"{"op":"set_layout","node":"chips","layout":"row","gap":8,"padding":"space.md","align":"center","wrap":true,"margin_top":40}"#,
        ),
        "set_page_size" => {
            Some(r#"{"op":"set_page_size","page":"page.main","w":"(px)794","h":"(px)1123"}"#)
        }
        "align_to_edge" => {
            Some(r#"{"op":"align_to_edge","node":"logo","edge":"right","margin":24}"#)
        }
        "create_recipe" => {
            Some(r#"{"op":"create_recipe","id":"recipe.scatter","kind":"scatter","seed":42}"#)
        }
        "update_recipe" => {
            Some(r#"{"op":"update_recipe","id":"recipe.scatter","kind":"scatter","detached":true}"#)
        }
        "delete_recipe" => Some(r#"{"op":"delete_recipe","id":"recipe.scatter"}"#),
        "set_default" => {
            Some(r#"{"op":"set_default","kind":"shape","style":"box","text_style":"box.label"}"#)
        }
        "remove_default" => Some(r#"{"op":"remove_default","page":"page.1","kind":"shape"}"#),
        "detach_pattern" => Some(r#"{"op":"detach_pattern","node":"dots"}"#),
        "set_page_transition" => Some(
            r#"{"op":"set_page_transition","page":"page.1","kind":"morph","duration_ms":300,"easing":"snappy"}"#,
        ),
        "set_page_notes" => {
            Some(r#"{"op":"set_page_notes","page":"page.1","notes":"Open with the architecture."}"#)
        }
        "set_node_motion" => Some(
            r#"{"op":"set_node_motion","node":"card.1","morph_key":"hero","step":1,"preset":"fade-up","duration_ms":240}"#,
        ),
        "clear_node_motion" => Some(r#"{"op":"clear_node_motion","node":"card.1"}"#),
        _ => None,
    }
}
