//! A press held on a widget and the pointer's way until it is let go,
//! anywhere (#1003: a task's line dragged in its list): what its
//! controls take (a box's button) is theirs, the rest is told as
//! [`Hold`]s, in the widget's own frame. In a scrollable, the frame is its
//! content's, and the part of it in view comes with each move: near its
//! edges the hand asks a frame at a time, for the list to scroll itself.

use std::time::Instant;

use iced::{
    Element, Event, Length, Point, Rectangle, Size, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, mouse, renderer,
        widget::{Operation, Tree, tree},
    },
    window,
};

/// How near the view's edge the hand scrolls the list, in px.
pub const EDGE: f32 = 28.0;

/// What the hand does, in the widget's frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Hold {
    /// A left press on it, which no control in it took.
    Press(Point),
    /// The pointer held moved, or a frame came while it rests near the
    /// view's edge: where it is, the part of the widget in view, and when.
    Move {
        at: Point,
        view: Rectangle,
        now: Instant,
    },
    /// Let go.
    Release,
}

/// How the pointer looks over it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// As its content says.
    Plain,
    /// `grab` over what it does not take.
    Grab,
    /// `grabbing` everywhere: a line is held.
    Grabbing,
}

/// `content`, its holds told through `on` (a message, or nothing).
pub fn held<'a, M: 'a>(
    content: impl Into<Element<'a, M>>,
    look: Look,
    on: impl Fn(Hold) -> Option<M> + 'a,
) -> Element<'a, M> {
    Element::new(Held {
        content: content.into(),
        look,
        on: Box::new(on),
    })
}

struct Held<'a, M> {
    content: Element<'a, M>,
    look: Look,
    on: Box<dyn Fn(Hold) -> Option<M> + 'a>,
}

/// What it keeps: the press held, and the hand's last place in the view
/// (where it stays as the list scrolls under it).
#[derive(Debug, Default)]
struct State {
    held: bool,
    last: Option<Point>,
}

impl State {
    /// The hand rests near an edge of `view` the list can scroll past.
    fn at_edge(&self, view: Rectangle, height: f32) -> bool {
        self.held
            && self.last.is_some_and(|at| {
                (at.y < EDGE && view.y > 0.5)
                    || (at.y > view.height - EDGE && view.y + view.height < height - 0.5)
            })
    }
}

impl<M> Widget<M, iced::Theme, iced::Renderer> for Held<'_, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        let bounds = layout.bounds();
        let origin = Vector::new(bounds.x, bounds.y);
        let view = Rectangle::new(
            Point::new(viewport.x - bounds.x, viewport.y - bounds.y),
            viewport.size(),
        );
        let state = tree.state.downcast_mut::<State>();
        let captured = shell.is_event_captured();
        let mut redraw = false;
        let told = match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) if !captured => {
                cursor.position_over(bounds).map(|at| {
                    state.held = true;
                    state.last = Some(at - origin - Vector::new(view.x, view.y));
                    Hold::Press(at - origin)
                })
            }
            // Outside a scrollable's view, its content's pointer levitates:
            // where it is still counts.
            Event::Mouse(mouse::Event::CursorMoved { .. }) if state.held => {
                cursor.land().position().map(|at| {
                    let at = at - origin;
                    state.last = Some(at - Vector::new(view.x, view.y));
                    redraw = state.at_edge(view, bounds.height);
                    Hold::Move {
                        at,
                        view,
                        now: Instant::now(),
                    }
                })
            }
            // The list scrolled under the hand, which stayed.
            Event::Window(window::Event::RedrawRequested(now))
                if state.at_edge(view, bounds.height) =>
            {
                redraw = true;
                state.last.map(|at| Hold::Move {
                    at: at + Vector::new(view.x, view.y),
                    view,
                    now: *now,
                })
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if state.held => {
                state.held = false;
                state.last = None;
                Some(Hold::Release)
            }
            _ => None,
        };
        if let Some(message) = told.and_then(|hold| (self.on)(hold)) {
            shell.publish(message);
        }
        if redraw {
            shell.request_redraw();
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        let inner = self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        );
        match self.look {
            Look::Grabbing => mouse::Interaction::Grabbing,
            Look::Grab
                if inner == mouse::Interaction::None
                    && cursor.position_over(layout.bounds()).is_some() =>
            {
                mouse::Interaction::Grab
            }
            Look::Grab | Look::Plain => inner,
        }
    }
}
