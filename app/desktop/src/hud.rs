//! The HUD for scripts, optional routing notices and safety alerts shows a list or a short message,
//! near the bottom of the screen. It is a borderless panel that never takes the focus, so typing
//! goes on in the app underneath.

use std::cell::RefCell;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSBox, NSBoxType, NSColor, NSFont, NSPanel, NSScreen, NSStatusWindowLevel, NSTextField,
    NSTitlePosition, NSView, NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

/// A list shows this long after the first call, so a single quick press never flashes it.
const DELAY: Duration = Duration::from_millis(180);
/// How long a message stays.
const MESSAGE_FOR: Duration = Duration::from_millis(1400);

#[derive(Clone, Debug)]
enum Content {
    List(Vec<String>, usize),
    Text(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Script,
    Notice,
    Safety,
}

#[derive(Default)]
struct State {
    /// Bumped by every change, so that delayed shows and hides of an older state do nothing.
    generation: u64,
    shown: Option<Source>,
    /// A list waiting for its delay.
    pending: Option<Content>,
}

impl State {
    fn start_message(&mut self, source: Source) -> Option<u64> {
        match source {
            Source::Notice if self.pending.is_some() || self.shown == Some(Source::Script) => return None,
            Source::Script | Source::Notice if self.shown == Some(Source::Safety) => return None,
            _ => {}
        }
        self.generation += 1;
        self.pending = None;
        self.shown = Some(source);
        Some(self.generation)
    }
}

/// Shows and hides the HUD from any thread; the drawing happens on the main thread.
#[derive(Clone, Default)]
pub struct Hud {
    state: Arc<Mutex<State>>,
}

impl Hud {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn list(&self, items: Vec<String>, index: usize) {
        let content = Content::List(items, index);
        let mut state = self.state();
        if state.shown == Some(Source::Safety) {
            return;
        }
        if state.shown == Some(Source::Notice) {
            // A routing notice should not bypass the delay for a new script list.
            state.shown = None;
            state.generation += 1;
        }
        if state.shown == Some(Source::Script) {
            state.generation += 1;
            let generation = state.generation;
            drop(state);
            schedule(&self.state, generation, Some(content));
            return;
        }
        let waiting = state.pending.replace(content).is_some();
        if waiting {
            return;
        }
        let generation = state.generation;
        drop(state);
        let shared = self.state.clone();
        let _ = dispatch2::DispatchQueue::main().after(DELAY.try_into().unwrap(), move || {
            let mut state = shared.lock().unwrap_or_else(PoisonError::into_inner);
            if state.generation == generation
                && let Some(content) = state.pending.take()
            {
                state.shown = Some(Source::Script);
                drop(state);
                schedule(&shared, generation, Some(content));
            }
        });
    }

    pub fn text(&self, text: String) {
        self.message(Source::Script, text);
    }

    pub fn notice(&self, text: String) {
        self.message(Source::Notice, text);
    }

    pub fn safety_pause(&self) {
        self.message(Source::Safety, "Routage interrompu · Pause de sécurité".into());
    }

    fn message(&self, source: Source, text: String) {
        let Some(generation) = self.state().start_message(source) else { return };
        schedule(&self.state, generation, Some(Content::Text(text)));
        let shared = self.state.clone();
        // Rapid layer changes must not create one sleeping thread per key press.
        let _ = dispatch2::DispatchQueue::main().after(MESSAGE_FOR.try_into().unwrap(), move || {
            let mut state = shared.lock().unwrap_or_else(PoisonError::into_inner);
            if state.generation == generation {
                state.shown = None;
                drop(state);
                schedule(&shared, generation, None);
            }
        });
    }

    pub fn hide(&self) {
        let mut state = self.state();
        if state.shown != Some(Source::Script) && state.pending.is_none() {
            return;
        }
        state.generation += 1;
        state.pending = None;
        state.shown = None;
        let generation = state.generation;
        drop(state);
        schedule(&self.state, generation, None);
    }
}

/// Draws `content` (or hides the HUD) on the main thread, unless something newer happened by then:
/// a draw queued late must not undo a later hide.
fn schedule(state: &Arc<Mutex<State>>, generation: u64, content: Option<Content>) {
    let state = state.clone();
    dispatch2::DispatchQueue::main().exec_async(move || {
        let current = state.lock().unwrap_or_else(PoisonError::into_inner).generation;
        if current == generation {
            draw(content.as_ref());
        }
    });
}

thread_local! {
    /// The panel, created on first use; it only ever lives on the main thread.
    static PANEL: RefCell<Option<Retained<NSPanel>>> = const { RefCell::new(None) };
}

const PADDING: f64 = 7.0;
const CELL: f64 = 50.0;
const GAP: f64 = 2.0;
/// Distance between the HUD and the bottom of the screen's visible area.
const FROM_BOTTOM: f64 = 88.0;

/// Draws `content`, or hides the HUD. Main thread only.
fn draw(content: Option<&Content>) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    PANEL.with(|panel| {
        let mut panel = panel.borrow_mut();
        let Some(content) = content else {
            if let Some(panel) = panel.as_ref() {
                panel.orderOut(None);
            }
            return;
        };
        let panel = panel.get_or_insert_with(|| make_panel(mtm));
        let (view, size) = match content {
            Content::List(items, index) => list_view(mtm, items, *index),
            Content::Text(text) => text_view(mtm, text),
        };
        let background = NSBox::initWithFrame(NSBox::alloc(mtm), NSRect::new(NSPoint::new(0.0, 0.0), size));
        background.setBoxType(NSBoxType::Custom);
        background.setTitlePosition(NSTitlePosition::NoTitle);
        background.setBorderWidth(0.0);
        background.setCornerRadius(14.0);
        background.setFillColor(&NSColor::colorWithSRGBRed_green_blue_alpha(0.094, 0.098, 0.114, 0.92));
        background.setContentViewMargins(NSSize::new(0.0, 0.0));
        background.setContentView(Some(&view));
        panel.setContentView(Some(&background));
        let origin = NSScreen::mainScreen(mtm).map_or(NSPoint::new(0.0, 0.0), |screen| {
            let area = screen.visibleFrame();
            NSPoint::new(area.origin.x + (area.size.width - size.width) / 2.0, area.origin.y + FROM_BOTTOM)
        });
        panel.setFrame_display(NSRect::new(origin, size), true);
        panel.orderFrontRegardless();
    });
}

fn make_panel(mtm: MainThreadMarker) -> Retained<NSPanel> {
    let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel;
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(CELL, CELL));
    let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
        NSPanel::alloc(mtm),
        frame,
        style,
        NSBackingStoreType::Buffered,
        false,
    );
    panel.setLevel(NSStatusWindowLevel);
    panel.setOpaque(false);
    panel.setBackgroundColor(Some(&NSColor::clearColor()));
    panel.setHasShadow(true);
    panel.setIgnoresMouseEvents(true);
    panel.setFloatingPanel(true);
    // The HUD belongs to background scripts, independently of the editor.
    panel.setCanHide(false);
    panel.setHidesOnDeactivate(false);
    panel.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    panel
}

fn label(mtm: MainThreadMarker, text: &str, size: f64) -> Retained<NSTextField> {
    let label = NSTextField::labelWithString(&NSString::from_str(text), mtm);
    label.setFont(Some(&NSFont::systemFontOfSize(size)));
    label.setTextColor(Some(&NSColor::whiteColor()));
    label.sizeToFit();
    label
}

/// The items side by side, the selected one on a lighter rounded cell.
fn list_view(mtm: MainThreadMarker, items: &[String], index: usize) -> (Retained<NSView>, NSSize) {
    let labels: Vec<Retained<NSTextField>> = items.iter().map(|item| label(mtm, item, 26.0)).collect();
    let widths: Vec<f64> = labels.iter().map(|label| (label.frame().size.width + 16.0).max(CELL)).collect();
    let width = PADDING * 2.0 + widths.iter().sum::<f64>() + GAP * widths.len().saturating_sub(1) as f64;
    let size = NSSize::new(width.max(CELL), CELL + PADDING * 2.0);
    let view = NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::new(0.0, 0.0), size));
    let mut x = PADDING;
    for (i, (label, cell_width)) in labels.iter().zip(&widths).enumerate() {
        let cell = NSRect::new(NSPoint::new(x, PADDING), NSSize::new(*cell_width, CELL));
        if i == index {
            let highlight = NSBox::initWithFrame(NSBox::alloc(mtm), cell);
            highlight.setBoxType(NSBoxType::Custom);
            highlight.setTitlePosition(NSTitlePosition::NoTitle);
            highlight.setBorderWidth(0.0);
            highlight.setCornerRadius(9.0);
            highlight.setFillColor(&NSColor::colorWithWhite_alpha(1.0, 0.17));
            view.addSubview(&highlight);
        }
        let text = label.frame().size;
        let origin = NSPoint::new(x + (cell_width - text.width) / 2.0, PADDING + (CELL - text.height) / 2.0);
        label.setFrame(NSRect::new(origin, text));
        view.addSubview(label);
        x += cell_width + GAP;
    }
    (view, size)
}

fn text_view(mtm: MainThreadMarker, text: &str) -> (Retained<NSView>, NSSize) {
    let label = label(mtm, text, 15.0);
    let text = label.frame().size;
    let size = NSSize::new(text.width + 28.0, text.height + 18.0);
    let view = NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::new(0.0, 0.0), size));
    label.setFrame(NSRect::new(NSPoint::new(14.0, 9.0), text));
    view.addSubview(&label);
    (view, size)
}

#[cfg(test)]
mod tests {
    use super::{Content, Hud, Source::*, State};

    #[test]
    fn resetting_scripts_leaves_routing_and_safety_messages_alone() {
        let hud = Hud::default();
        for source in [Notice, Safety] {
            let generation = hud.state().start_message(source).unwrap();
            hud.hide();
            assert_eq!(hud.state().generation, generation);
        }
    }

    #[test]
    fn notices_yield_to_script_output_and_safety_alerts() {
        let mut state = State::default();
        let initial = state.start_message(Notice).unwrap();
        assert_ne!(state.start_message(Notice).unwrap(), initial);
        let script = state.start_message(Script).unwrap();
        assert_eq!(state.start_message(Notice), None);
        assert_eq!(state.generation, script);
        let mut state = State { pending: Some(Content::List(vec!["A".into()], 0)), ..Default::default() };
        assert_eq!(state.start_message(Notice), None);
        assert!(state.pending.is_some());
        let alert = state.start_message(Safety).unwrap();
        assert!(state.pending.is_none());
        assert_eq!(state.start_message(Notice), None);
        assert_eq!(state.start_message(Script), None);
        assert_eq!(state.generation, alert);
    }
}
