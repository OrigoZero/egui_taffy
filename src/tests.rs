//! A pass stands when every node it drew is where the layout it ends with puts it.

use egui::{Rect, Vec2, vec2};
use taffy::prelude::*;

use crate::{
    ContentSize, ContentWidths, LayoutChange, Measure, TuiBuilderLogic, TuiContainerResponse,
    layout_causes, tid, tui,
};

/// One box of a test tree: a container of others, or a leaf with a content.
#[derive(Clone, Debug, PartialEq)]
struct Item {
    name: u32,
    width: Option<f32>,
    height: Option<f32>,
    column: bool,
    content: Vec2,
    children: Vec<Item>,
}

impl Item {
    fn leaf(name: u32, content: Vec2) -> Self {
        Self {
            name,
            width: None,
            height: None,
            column: false,
            content,
            children: Vec::new(),
        }
    }

    fn holding(name: u32, column: bool, children: Vec<Item>) -> Self {
        Self {
            name,
            width: None,
            height: None,
            column,
            content: Vec2::ZERO,
            children,
        }
    }

    fn sized(mut self, width: f32, height: f32) -> Self {
        self.width = Some(width);
        self.height = Some(height);
        self
    }

    fn style(&self) -> Style {
        let side = |side: Option<f32>| side.map_or(Dimension::AUTO, length);
        Style {
            flex_direction: if self.column {
                FlexDirection::Column
            } else {
                FlexDirection::Row
            },
            align_items: AlignItems::FLEX_START,
            size: Size {
                width: side(self.width),
                height: side(self.height),
            },
            flex_shrink: 0.0,
            ..Default::default()
        }
    }
}

type Drawn = Vec<(u32, Rect)>;

/// The id of the node that draws the item `name`, stored by the pass that adds it.
fn node_of(ctx: &egui::Context, name: u32) -> egui::Id {
    ctx.data(|data| data.get_temp(egui::Id::unique(("node", name))))
        .expect("drawn")
}

fn draw(tui: &mut crate::Tui, item: &Item, drawn: &mut Drawn) {
    let node = tui.resolve_id(&tid(item.name));
    tui.egui_ctx()
        .data_mut(|data| data.insert_temp(egui::Id::unique(("node", item.name)), node));
    let builder = tui.id(tid(item.name)).style(item.style());
    if item.children.is_empty() {
        builder.ui_manual(|_ui, container| {
            drawn.push((item.name, container.full_container()));
            TuiContainerResponse {
                inner: (),
                min_size: item.content,
                intrinsic_size: None,
                max_size: item.content,
                infinite: egui::Vec2b::FALSE,
            }
        });
    } else {
        builder.add(|tui| {
            drawn.push((item.name, tui.taffy_container().full_container()));
            for child in &item.children {
                draw(tui, child, drawn);
            }
        });
    }
}

fn root_id() -> egui::Id {
    egui::Id::unique("tested tui")
}

/// One pass over `items` in a column: the box each was drawn at, and whether the pass asked for
/// another.
fn pass(ctx: &egui::Context, items: &[Item]) -> (Drawn, bool) {
    let mut drawn = Vec::new();
    ctx.begin_pass(egui::RawInput {
        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(800.0, 600.0))),
        ..Default::default()
    });
    let mut ui = egui::Ui::new(
        ctx.clone(),
        egui::Id::unique("host"),
        egui::UiBuilder::new(),
    );
    let column = Style {
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::FLEX_START,
        ..Default::default()
    };
    tui(&mut ui, root_id())
        .reserve_available_width()
        .style(column)
        .show(|tui| {
            for item in items {
                draw(tui, item, &mut drawn);
            }
        });
    let mut output = ctx.end_pass();
    output.textures_delta.clear();
    let asked = output.platform_output.requested_discard();
    (drawn, asked)
}

/// Run passes until one stands: the boxes it drew and how many it took.
fn settle(ctx: &egui::Context, items: &[Item]) -> (Drawn, usize) {
    for passes in 1..=8 {
        let (drawn, asked) = pass(ctx, items);
        if !asked {
            return (drawn, passes);
        }
    }
    panic!("the layout never settled: {items:?}");
}

fn rect_of(drawn: &Drawn, name: u32) -> Rect {
    drawn
        .iter()
        .find(|(drawn, _)| *drawn == name)
        .map(|(_, rect)| *rect)
        .expect("drawn")
}

/// A track of a fixed size around a fill `width` wide, between two labels.
fn bar(width: f32, value: f32) -> Vec<Item> {
    vec![
        Item::leaf(1, vec2(40.0, 10.0)),
        Item::holding(2, false, vec![Item::leaf(3, Vec2::ZERO).sized(width, 6.0)])
            .sized(128.0, 6.0),
        Item::holding(4, false, vec![Item::leaf(5, vec2(value, 10.0))]).sized(100.0, 10.0),
        Item::leaf(6, vec2(30.0, 10.0)),
    ]
}

#[test]
fn a_size_that_moves_nothing_drawn_before_it_settles_in_its_own_pass() {
    let ctx = egui::Context::default();
    settle(&ctx, &bar(10.0, 20.0));
    for width in [60.0, 12.5, 128.0] {
        let (drawn, asked) = pass(&ctx, &bar(width, 20.0));
        assert!(
            !asked,
            "a fill {width} wide in a fixed track is drawn at its width in one pass"
        );
        assert_eq!(rect_of(&drawn, 3).width(), width.round());
        let (again, asked) = pass(&ctx, &bar(width, 20.0));
        assert!(
            !asked && again == drawn,
            "the next pass draws the same picture"
        );
    }
}

#[test]
fn a_content_that_moves_no_box_asks_for_no_pass() {
    let ctx = egui::Context::default();
    settle(&ctx, &bar(10.0, 20.0));
    // The leaf that holds the content keeps its box when the leaf states one.
    let stated = |value: f32| {
        vec![
            Item::leaf(1, vec2(value, 10.0)).sized(100.0, 10.0),
            Item::leaf(2, vec2(5.0, 5.0)),
        ]
    };
    settle(&ctx, &stated(20.0));
    let (_, asked) = pass(&ctx, &stated(35.0));
    assert!(
        !asked,
        "a content measuring another size in a box of a stated size moves nothing"
    );
}

#[test]
fn a_change_that_moves_a_drawn_node_asks_for_one_pass_and_names_its_cause() {
    let ctx = egui::Context::default();
    settle(&ctx, &bar(10.0, 20.0));
    let (_, asked) = pass(&ctx, &bar(10.0, 33.0));
    assert!(
        asked,
        "the leaf was drawn at the width its old content took"
    );
    let causes = layout_causes(&ctx, root_id());
    assert_eq!(causes.len(), 1, "{causes:?}");
    assert_eq!(causes[0].change.to_string(), "content width 20 to 33");
    assert_eq!(causes[0].node, node_of(&ctx, 5));
    let (drawn, asked) = pass(&ctx, &bar(10.0, 33.0));
    assert!(!asked && rect_of(&drawn, 5).width() == 33.0);
    assert!(
        layout_causes(&ctx, root_id()).is_empty(),
        "a pass that stands has no cause"
    );

    // A track that grows moves the row after it, which is drawn after it, and the root around it.
    let mut taller = bar(10.0, 33.0);
    taller[1] = taller[1].clone().sized(128.0, 20.0);
    let (_, asked) = pass(&ctx, &taller);
    assert!(asked, "the root was drawn before the row in it grew");
    assert_eq!(
        layout_causes(&ctx, root_id())[0].change,
        LayoutChange::Style(vec!["height"])
    );
}

#[test]
fn a_root_nothing_is_drawn_at_grows_with_its_content_in_one_pass() {
    // A root as wide as its content, holding a row of a stated width over a leaf.
    let show = |ctx: &egui::Context, width: f32, drawn_root: bool| {
        let items = [
            Item::holding(1, false, vec![Item::leaf(2, vec2(10.0, 10.0))]).sized(width, 10.0),
            Item::leaf(3, vec2(20.0, 10.0)),
        ];
        let mut drawn = Vec::new();
        ctx.begin_pass(egui::RawInput::default());
        let mut ui = egui::Ui::new(
            ctx.clone(),
            egui::Id::unique("host"),
            egui::UiBuilder::new(),
        );
        let hugging = tui(&mut ui, root_id()).style(Style {
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::FLEX_START,
            ..Default::default()
        });
        let hugging = if drawn_root {
            hugging
        } else {
            hugging.undrawn_root()
        };
        hugging.show(|tui| {
            for item in &items {
                draw(tui, item, &mut drawn);
            }
        });
        let taken = ui.min_rect().width();
        let mut output = ctx.end_pass();
        output.textures_delta.clear();
        (drawn, taken, output.platform_output.requested_discard())
    };
    for drawn_root in [true, false] {
        let ctx = egui::Context::default();
        show(&ctx, 100.0, drawn_root);
        assert!(!show(&ctx, 100.0, drawn_root).2, "the tree settles");
        for width in [160.0, 60.0] {
            let (drawn, taken, asked) = show(&ctx, width, drawn_root);
            assert_eq!(
                asked, drawn_root,
                "only a box something is drawn at is drawn again"
            );
            assert_eq!((rect_of(&drawn, 1).width(), taken), (width, width));
            let (again, _, asked) = show(&ctx, width, drawn_root);
            assert!(!asked && again == drawn, "the next pass draws the same");
        }
    }
}

#[test]
fn a_node_added_is_drawn_on_the_next_pass() {
    let ctx = egui::Context::default();
    settle(&ctx, &bar(10.0, 20.0));
    let mut more = bar(10.0, 20.0);
    more.push(Item::leaf(9, vec2(10.0, 10.0)));
    let (_, asked) = pass(&ctx, &more);
    assert!(asked);
    assert!(
        layout_causes(&ctx, root_id())
            .iter()
            .any(|cause| cause.change == LayoutChange::Added)
    );
}

/// A small deterministic generator (xorshift).
struct Draws(u64);

impl Draws {
    fn next(&mut self, below: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % u64::from(below)) as u32
    }
}

fn edit(items: &mut Vec<Item>, draws: &mut Draws, names: &mut u32) {
    let at = draws.next(items.len() as u32) as usize;
    match draws.next(8) {
        0 => {
            *names += 1;
            items.insert(at, Item::leaf(*names, vec2(draws.next(40) as f32, 10.0)));
        }
        1 if items.len() > 1 => {
            items.remove(at);
        }
        2 => {
            let to = draws.next(items.len() as u32) as usize;
            items.swap(at, to);
        }
        3 => items[at].width = Some(draws.next(90) as f32),
        4 => items[at].height = Some(draws.next(30) as f32),
        5 => items[at].width = None,
        6 => items[at].content = vec2(draws.next(60) as f32, draws.next(20) as f32),
        _ if !items[at].children.is_empty() => edit(&mut items[at].children, draws, names),
        _ => {}
    }
}

/// Every change of a walk that states more of them than are each laid out ahead is drawn where
/// it belongs once the passes end.
#[test]
fn a_walk_of_many_changes_settles() {
    let ctx = egui::Context::default();
    let rows = |width: f32| -> Vec<Item> {
        (0..100_u32)
            .map(|row| {
                let fill = Item::leaf(1000 + row, Vec2::ZERO).sized(width + (row % 7) as f32, 4.0);
                Item::holding(row + 1, false, vec![fill]).sized(128.0, 5.0)
            })
            .collect()
    };
    settle(&ctx, &rows(10.0));
    let (drawn, passes) = settle(&ctx, &rows(50.0));
    assert_eq!(passes, 2);
    let (fresh, _) = settle(&egui::Context::default(), &rows(50.0));
    assert_eq!(drawn, fresh);
}

/// However a tree is edited, the pass that stands draws every node where a tree built from
/// nothing draws it.
#[test]
fn a_pass_that_stands_is_the_picture_a_new_tree_draws() {
    for seed in 1..=60_u64 {
        let mut draws = Draws(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut names = 100;
        let mut items = vec![
            Item::holding(
                1,
                false,
                vec![
                    Item::leaf(2, vec2(20.0, 10.0)),
                    Item::leaf(3, vec2(9.0, 12.0)),
                ],
            ),
            Item::holding(
                4,
                true,
                vec![
                    Item::leaf(5, vec2(20.0, 10.0)),
                    Item::leaf(6, vec2(9.0, 12.0)),
                ],
            )
            .sized(60.0, 40.0),
            Item::leaf(7, vec2(30.0, 10.0)),
        ];
        let ctx = egui::Context::default();
        settle(&ctx, &items);
        for step in 0..12 {
            for _ in 0..=draws.next(3) {
                edit(&mut items, &mut draws, &mut names);
            }
            let (drawn, _) = settle(&ctx, &items);
            let (fresh, _) = settle(&egui::Context::default(), &items);
            assert_eq!(drawn, fresh, "seed {seed}, step {step}: {items:?}");
        }
    }
}

/// A pass that shows a column of two leaves in a box of `width`, the first of them text that
/// reads on one line `text` wide and wraps down to 10, answering the widths its content asks for
/// and whether it asked for another pass.
fn measured_column(ctx: &egui::Context, width: f32, text: f32) -> (ContentWidths, bool) {
    let mut widths = ContentWidths::default();
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        let hugging = Style {
            flex_direction: FlexDirection::Column,
            padding: taffy::Rect::length(4.0_f32),
            ..Default::default()
        };
        let filling = Style {
            size: Size {
                width: length(width),
                height: auto(),
            },
            ..hugging.clone()
        };
        let ((), asked) = tui(ui, egui::Id::unique("measured"))
            .reserve_width(width)
            .style(filling)
            .show_measured(hugging, |tui| {
                for (name, min, max) in [(1_u32, 10.0, text), (2, 30.0, 30.0)] {
                    tui.id(tid(name)).ui_manual(|_, _| TuiContainerResponse {
                        inner: (),
                        min_size: vec2(min, 10.0),
                        intrinsic_size: None,
                        max_size: vec2(max, 10.0),
                        infinite: egui::Vec2b::FALSE,
                    });
                }
            });
        widths = asked;
    });
    output.textures_delta.clear();
    (widths, output.platform_output.requested_discard())
}

/// The widths a root's content asks for are the content's in every box the root stands in, on the
/// very pass that changes the content, and asking for them costs no pass of its own.
#[test]
fn a_root_answers_the_widths_its_content_asks_for_in_any_box() {
    let ctx = egui::Context::default();
    let asks = |max_content: f32| ContentWidths {
        max_content,
        min_content: 38.0,
    };
    assert_eq!(
        measured_column(&ctx, 0.0, 200.0).0,
        asks(208.0),
        "the pass that adds the nodes"
    );
    for width in [0.0, 60.0, 208.0, 900.0] {
        measured_column(&ctx, width, 200.0);
        let (widths, again) = measured_column(&ctx, width, 200.0);
        assert_eq!(widths, asks(208.0), "in a box {width} wide");
        assert!(!again, "a box {width} wide that nothing changed in stands");
    }
    assert_eq!(
        measured_column(&ctx, 900.0, 50.0).0,
        asks(58.0),
        "the pass that narrows the text"
    );
}

/// A pass that shows a column as tall as its box of `height`, holding a leaf of `content` points
/// and a leaf that takes the room left and needs 20, answering what the column asks for and
/// whether the pass asked for another.
fn filling_column(ctx: &egui::Context, height: f32, content: f32) -> (ContentSize, bool) {
    let mut asked = ContentSize::default();
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        let hugging = Style {
            flex_direction: FlexDirection::Column,
            padding: taffy::Rect::length(4.0_f32),
            size: Size {
                width: length(100.0_f32),
                height: auto(),
            },
            ..Default::default()
        };
        let mut filling = hugging.clone();
        filling.size.height = length(height);
        let measure = Measure {
            widths_as: None,
            height_as: Some(hugging),
        };
        ((), asked) = tui(ui, egui::Id::unique("filling"))
            .reserve_width(100.0)
            .reserve_height(height)
            .style(filling)
            .show_measuring(measure, |tui| {
                for (name, grow, least, most) in
                    [(1_u32, 0.0, content, content), (2, 1.0, 20.0, height)]
                {
                    tui.id(tid(name))
                        .mut_style(|style| {
                            style.flex_grow = grow;
                            style.flex_shrink = 0.0;
                        })
                        .ui_manual(|_, _| TuiContainerResponse {
                            inner: (),
                            min_size: vec2(10.0, least),
                            intrinsic_size: None,
                            max_size: vec2(10.0, most.max(least)),
                            infinite: egui::Vec2b::FALSE,
                        });
                }
            });
    });
    output.textures_delta.clear();
    (asked, output.platform_output.requested_discard())
}

/// The height a root's content asks for is the content's in every box the root fills, on the very
/// pass that changes the content, and asking for it costs no pass of its own.
#[test]
fn a_root_answers_the_height_its_content_asks_for_in_any_box() {
    let ctx = egui::Context::default();
    assert_eq!(
        filling_column(&ctx, 0.0, 50.0).0.height,
        Some(78.0),
        "the pass that adds the nodes"
    );
    for height in [0.0, 60.0, 78.0, 900.0, 78.0] {
        filling_column(&ctx, height, 50.0);
        let (asked, again) = filling_column(&ctx, height, 50.0);
        assert_eq!(asked.height, Some(78.0), "in a box {height} tall");
        assert_eq!(asked.widths, None, "the widths are not asked for");
        assert!(
            asked.taken.y >= height,
            "the root fills a box {height} tall"
        );
        assert!(!again, "a box {height} tall that nothing changed in stands");
    }
    assert_eq!(
        filling_column(&ctx, 900.0, 30.0).0.height,
        Some(58.0),
        "the pass that shortens the content"
    );
}
