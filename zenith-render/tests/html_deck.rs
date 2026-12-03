use zenith_core::{BytesAssetProvider, Color, GradientPaint, GradientStop, default_provider};
use zenith_render::{
    HtmlDeckOptions, HtmlSlide, SvgOptions, render_html_deck, render_svg_with_options,
    render_svg_with_prefix,
};
use zenith_scene::{Paint, Scene, SceneCommand, ShadowSpec};

fn gradient_scene(node_id: &str) -> Scene {
    let mut scene = Scene::new(640.0, 360.0);
    scene.commands.push(SceneCommand::BeginNode {
        id: node_id.to_owned(),
        motion_key: Some("hero".to_owned()),
    });
    scene.commands.push(SceneCommand::FillRect {
        x: 20.0,
        y: 20.0,
        w: 200.0,
        h: 120.0,
        paint: Paint::Gradient(GradientPaint {
            angle_deg: 90.0,
            stops: vec![
                GradientStop {
                    offset: 0.0,
                    color: Color::srgb(255, 0, 0, 255),
                },
                GradientStop {
                    offset: 1.0,
                    color: Color::srgb(0, 0, 255, 255),
                },
            ],
            radial: false,
            center_x: None,
            center_y: None,
            radius_frac: None,
        }),
    });
    scene.commands.push(SceneCommand::EndNode);
    scene
}

#[test]
fn multi_slide_html_prefixes_svg_defs_and_preserves_node_groups() {
    let fonts = default_provider();
    let assets = BytesAssetProvider::new();

    let s0 = gradient_scene("card.a");
    let s1 = gradient_scene("card.b");

    let svg0 = String::from_utf8(
        render_svg_with_prefix(&s0, &fonts, &assets, SvgOptions::default(), "p0_")
            .unwrap()
            .bytes,
    )
    .unwrap();
    let svg1 = String::from_utf8(
        render_svg_with_prefix(&s1, &fonts, &assets, SvgOptions::default(), "p1_")
            .unwrap()
            .bytes,
    )
    .unwrap();

    assert!(svg0.contains("id=\"p0_gradient0\""));
    assert!(svg0.contains("url(#p0_gradient0)"));
    assert!(svg0.contains("<g data-zen-id=\"card.a\" data-zen-motion-key=\"hero\">"));
    assert!(svg1.contains("id=\"p1_gradient0\""));
    assert!(svg1.contains("url(#p1_gradient0)"));
    assert!(svg1.contains("<g data-zen-id=\"card.b\" data-zen-motion-key=\"hero\">"));

    let html = String::from_utf8(
        render_html_deck(
            &[
                HtmlSlide {
                    page_id: "page.1",
                    width: 640.0,
                    height: 360.0,
                    svg: &svg0,
                    notes: Some("Slide 1"),
                    motion_json: None,
                    auto_advance_ms: None,
                },
                HtmlSlide {
                    page_id: "page.2",
                    width: 640.0,
                    height: 360.0,
                    svg: &svg1,
                    notes: None,
                    motion_json: None,
                    auto_advance_ms: None,
                },
            ],
            &HtmlDeckOptions::default(),
        )
        .unwrap(),
    )
    .unwrap();

    assert!(html.contains("p0_gradient0"));
    assert!(html.contains("p1_gradient0"));
    assert!(html.contains("data-zen-id=\"card.a\""));
    assert!(html.contains("data-zen-id=\"card.b\""));
}

#[test]
fn shadowed_leaf_node_stays_wrapped_inside_node_group() {
    let fonts = default_provider();
    let assets = BytesAssetProvider::new();

    let mut scene = Scene::new(320.0, 200.0);
    scene.commands.push(SceneCommand::BeginNode {
        id: "box.shadow".to_owned(),
        motion_key: None,
    });
    scene.commands.push(SceneCommand::BeginShadow {
        shadows: vec![ShadowSpec {
            dx: 4.0,
            dy: 4.0,
            blur: 6.0,
            color: Color::srgb(0, 0, 0, 128),
        }],
    });
    scene.commands.push(SceneCommand::FillRect {
        x: 40.0,
        y: 40.0,
        w: 120.0,
        h: 80.0,
        paint: Paint::solid(Color::srgb(240, 244, 248, 255)),
    });
    scene.commands.push(SceneCommand::EndShadow);
    scene.commands.push(SceneCommand::EndNode);

    let out = render_svg_with_options(&scene, &fonts, &assets, SvgOptions::default()).unwrap();
    let svg = String::from_utf8(out.bytes).unwrap();
    assert_eq!(out.rasterized_regions.len(), 1);
    let open = svg.find("<g data-zen-id=\"box.shadow\">").unwrap();
    let img = svg.find("<image ").unwrap();
    let close = svg[img..].find("</g>").unwrap();
    assert!(open < img);
    assert!(close > 0);
}
