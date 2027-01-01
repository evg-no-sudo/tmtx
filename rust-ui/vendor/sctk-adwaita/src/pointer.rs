use std::time::Duration;

use smithay_client_toolkit::reexports::csd_frame::{
    CursorIcon, FrameAction, ResizeEdge, WindowManagerCapabilities, WindowState,
};

use crate::{buttons::ButtonKind, parts::Rect};

/// Time to register the next click as a double click.
///
/// The value is the same as the default in gtk4.
const DOUBLE_CLICK_DURATION: Duration = Duration::from_millis(400);

/// The state of the mouse input inside the decorations frame.
#[derive(Debug, Default)]
pub(crate) struct MouseState {
    pub location: Location,

    /// The surface local location inside the surface.
    position: (f64, f64),

    /// Cinnamon may report a bogus enter position after dismissing the menu.
    last_menu_position: Option<(i32, i32)>,

    /// The instant of the last click.
    last_normal_click: Option<Duration>,
}

impl MouseState {
    /// The normal click on decorations frame was made.
    pub fn click(
        &mut self,
        timestamp: Duration,
        pressed: bool,
        resizable: bool,
        state: &WindowState,
        wm_capabilities: &WindowManagerCapabilities,
    ) -> Option<FrameAction> {
        self.last_menu_position = None;
        let maximized = state.contains(WindowState::MAXIMIZED);
        let action = match self.location {
            Location::Top if resizable => FrameAction::Resize(ResizeEdge::Top),
            Location::TopLeft if resizable => FrameAction::Resize(ResizeEdge::TopLeft),
            Location::Left if resizable => FrameAction::Resize(ResizeEdge::Left),
            Location::BottomLeft if resizable => FrameAction::Resize(ResizeEdge::BottomLeft),
            Location::Bottom if resizable => FrameAction::Resize(ResizeEdge::Bottom),
            Location::BottomRight if resizable => FrameAction::Resize(ResizeEdge::BottomRight),
            Location::Right if resizable => FrameAction::Resize(ResizeEdge::Right),
            Location::TopRight if resizable => FrameAction::Resize(ResizeEdge::TopRight),
            Location::Button(ButtonKind::Close) if !pressed => FrameAction::Close,
            Location::Button(ButtonKind::Maximize) if !pressed && !maximized => {
                FrameAction::Maximize
            }
            Location::Button(ButtonKind::Maximize) if !pressed && maximized => {
                FrameAction::UnMaximize
            }
            Location::Button(ButtonKind::Minimize) if !pressed => FrameAction::Minimize,
            Location::Head
                if pressed && wm_capabilities.contains(WindowManagerCapabilities::MAXIMIZE) =>
            {
                match self.last_normal_click.replace(timestamp) {
                    Some(last) if timestamp.saturating_sub(last) < DOUBLE_CLICK_DURATION => {
                        if maximized {
                            FrameAction::UnMaximize
                        } else {
                            FrameAction::Maximize
                        }
                    }
                    _ => FrameAction::Move,
                }
            }
            Location::Head if pressed => FrameAction::Move,
            _ => return None,
        };

        Some(action)
    }

    /// Alternative click on decorations frame was made.
    pub fn alternate_click(
        &mut self,
        pressed: bool,
        wm_capabilities: &WindowManagerCapabilities,
        header: Rect,
    ) -> Option<FrameAction> {
        self.last_normal_click = None;
        if !pressed
            || !matches!(self.location, Location::Head | Location::Button(_))
            || !wm_capabilities.contains(WindowManagerCapabilities::WINDOW_MENU)
        {
            return None;
        }

        let (x, y) = self.position;
        // On re-entry after dismissing the menu, Muffin can send (0, 0)
        // or an out-of-bounds x with y=0 until the next motion event.
        let previous = self.last_menu_position.filter(|&(px, py)| {
            y == 0.0
                && (x <= 1.0 || x >= f64::from(header.width))
                && (0..header.width as i32).contains(&px)
                && (0..header.height as i32).contains(&py)
        });
        let (x, y) = previous.unwrap_or((x as i32, y as i32));
        self.last_menu_position = is_cinnamon().then_some((x, y));
        Some(FrameAction::ShowMenu(header.x + x, header.y + y))
    }

    /// The mouse moved inside the decorations frame.
    pub fn moved(&mut self, location: Location, x: f64, y: f64, resizable: bool) -> CursorIcon {
        if self.location != Location::None || location != Location::Head {
            self.last_menu_position = None;
        }
        self.location = location;
        self.position = (x, y);
        match self.location {
            _ if !resizable => CursorIcon::Default,
            Location::Top => CursorIcon::NResize,
            Location::TopRight => CursorIcon::NeResize,
            Location::Right => CursorIcon::EResize,
            Location::BottomRight => CursorIcon::SeResize,
            Location::Bottom => CursorIcon::SResize,
            Location::BottomLeft => CursorIcon::SwResize,
            Location::Left => CursorIcon::WResize,
            Location::TopLeft => CursorIcon::NwResize,
            _ => CursorIcon::Default,
        }
    }

    /// The mouse left the decorations frame.
    pub fn left(&mut self) {
        // Reset only the location.
        self.location = Location::None;
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub enum Location {
    #[default]
    None,
    Head,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
    TopLeft,
    Button(ButtonKind),
}

fn is_cinnamon() -> bool {
    ["XDG_CURRENT_DESKTOP", "XDG_SESSION_DESKTOP"]
        .iter()
        .any(|key| {
            std::env::var(key).is_ok_and(|value| {
                value.split(':').any(|name| {
                    name.eq_ignore_ascii_case("X-Cinnamon") || name.eq_ignore_ascii_case("Cinnamon")
                })
            })
        })
}

#[cfg(test)]
mod menu_tests {
    use super::*;
    use crate::theme::HEADER_SIZE;

    const HEADER: Rect = Rect {
        x: 0,
        y: -(HEADER_SIZE as i32),
        width: 800,
        height: HEADER_SIZE,
    };
    const MENU: WindowManagerCapabilities = WindowManagerCapabilities::WINDOW_MENU;

    #[test]
    fn click_maps_to_the_same_point_with_and_without_borders() {
        for (borders, local_x) in [(true, 456.), (false, 455.)] {
            let mut mouse = MouseState::default();
            mouse.moved(Location::Head, local_x, 17., true);
            let header = HEADER.header_bounds(borders);
            assert!(matches!(
                mouse.alternate_click(true, &MENU, header),
                Some(FrameAction::ShowMenu(455, -18))
            ));
            assert!(mouse.alternate_click(false, &MENU, header).is_none());
        }
    }

    #[test]
    fn cinnamon_reentry_only_reuses_anchor_until_real_motion() {
        for x in [0., 1., -768., 3_039_232.] {
            let mut mouse = MouseState {
                last_menu_position: Some((455, 17)),
                ..Default::default()
            };
            mouse.left();
            mouse.moved(Location::Head, x, 0., true);
            assert!(matches!(
                mouse.alternate_click(true, &MENU, HEADER),
                Some(FrameAction::ShowMenu(455, -18))
            ));
            mouse.left();
            mouse.moved(Location::Head, x, 0., true);
            mouse.moved(Location::Head, 0., 0., true);
            assert!(matches!(
                mouse.alternate_click(true, &MENU, HEADER),
                Some(FrameAction::ShowMenu(0, -35))
            ));
        }
    }

    #[test]
    fn requires_header_and_menu_capability() {
        let mut mouse = MouseState::default();
        mouse.moved(Location::Top, 450., 2., true);
        assert!(mouse.alternate_click(true, &MENU, HEADER).is_none());
        mouse.moved(Location::Head, 450., 2., true);
        assert!(mouse
            .alternate_click(true, &WindowManagerCapabilities::empty(), HEADER)
            .is_none());
    }
}
