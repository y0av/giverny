//! Parked tabs: Claude or Codex tabs with no agent running behind them.
//!
//! An idle agent holds a few hundred MB for as long as its tab is open, and
//! people keep tabs open to come back to. A parked tab gives that memory
//! back: its terminal is closed (the conversation is on disk, and resumes
//! from there exactly as it does after a restart), and what the tab shows in
//! the meantime is the last screen its agent drew, grayed, with a button to
//! resume it. Every agent tab starts parked after a restart.
//!
//! Parking closes the terminal rather than typing `/exit` into it: an unsent
//! draft in the prompt would take the `/exit` as more text and send it as a
//! message. A closed terminal is what quitting Giverny has always done to
//! every agent, and both Claude Code and Codex keep the conversation whole
//! through it.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use egui::{Align2, Color32, FontId, Rect, Sense, Stroke, StrokeKind, UiBuilder, Vec2};
use giverny_core::agent::AgentState;
use giverny_core::tabs::TabId;
use giverny_term::frozen::{FrozenView, Saved};
use giverny_term::render::opacity::see_through;
use giverny_term::widget::RenderShared;

use crate::chrome::Chrome;

/// Height of the bar under a parked tab's screen.
const BAR_H: f32 = 60.0;

/// The resume button: centred and roomy, but drawn quiet like the settings
/// button, so a window of parked tabs is not a wall of accent colour.
const BUTTON: Vec2 = Vec2::new(200.0, 34.0);

/// How long a resuming tab keeps its preview up at most: past it, whatever
/// the terminal shows is the better answer.
const RESUME_COVER_MAX: Duration = Duration::from_secs(12);
/// After the agent says it has started (or a fullscreen one takes the alt
/// screen), the preview stays this much longer, for its first screen to be
/// drawn under it.
const RESUME_SETTLE: Duration = Duration::from_millis(500);
/// How long after a park its agent's "session ended" is taken as the park
/// itself, not the conversation ending.
const QUIET_FOR: Duration = Duration::from_secs(30);

/// Why a tab cannot be parked right now, as the menu says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blocked {
    /// No agent conversation in it.
    NoAgent,
    /// Not running: already parked, or its shell has exited.
    NotLive,
    Working,
    WaitingOnYou,
    /// Background shells or subagents of its agent are still running:
    /// closing the terminal would end them.
    Background,
}

impl Blocked {
    pub fn why(self) -> &'static str {
        match self {
            Blocked::NoAgent => "no Claude or Codex conversation in this tab",
            Blocked::NotLive => "already parked",
            Blocked::Working => "the agent is working",
            Blocked::WaitingOnYou => "the agent is waiting on you",
            Blocked::Background => "something it started still runs in the background",
        }
    }
}

/// Whether an agent in `state`, with `background` work, may be parked.
pub fn parkable(state: AgentState, background: bool) -> Result<(), Blocked> {
    match state {
        AgentState::Busy => Err(Blocked::Working),
        AgentState::NeedsYou => Err(Blocked::WaitingOnYou),
        _ if background => Err(Blocked::Background),
        _ => Ok(()),
    }
}

/// Flags a resumed Claude does not get back: it is started again with
/// `claude --resume <id>` and nothing else, so what these gave it (another
/// directory, its MCP servers, settings, tool rules, a permission mode) would
/// be gone. A tab whose agent was started with one is not parked by itself;
/// by hand it still can be.
const LOST_ON_RESUME: &[&str] = &[
    "--add-dir",
    "--mcp-config",
    "--settings",
    "--allowedTools",
    "--allowed-tools",
    "--disallowedTools",
    "--disallowed-tools",
    "--permission-mode",
    "--dangerously-skip-permissions",
    "--plugin-dir",
    "--agents",
    "--append-system-prompt",
    "--system-prompt",
];

/// Whether the command a tab last ran comes back whole from a resume.
pub fn survives_resume(command: Option<&str>) -> bool {
    command.is_none_or(|cmd| {
        !cmd.split_whitespace().any(|word| {
            LOST_ON_RESUME
                .iter()
                .any(|flag| word.split('=').next() == Some(*flag))
        })
    })
}

/// A live tab's idleness: since when nothing has happened in it, by its
/// agent's turns and by your typing. What the screen does is not counted: a
/// status line can redraw at rest, and an agent at rest is idle whatever it
/// draws.
struct Activity {
    input: u64,
    since: Instant,
    /// The input count when its agent last finished a turn: anything typed
    /// after that may be a draft still in the prompt.
    input_at_turn_end: Option<u64>,
}

/// A tab coming back from parked: its preview stays over the terminal until
/// the agent has drawn its own screen.
struct Resuming {
    since: Instant,
    /// When the agent was first seen started: its session-start hook, or a
    /// fullscreen agent taking the alt screen.
    started: Option<Instant>,
}

#[derive(Default)]
pub struct Park {
    /// Previews of parked tabs, read from disk the first time each is drawn
    /// (`None`: nothing was saved for it).
    views: HashMap<TabId, Option<FrozenView>>,
    resuming: HashMap<TabId, Resuming>,
    /// Tabs parked a moment ago, until when their agent's end is quiet.
    quiet: HashMap<TabId, Instant>,
    activity: HashMap<TabId, Activity>,
    /// Codex tabs whose resume was asked for with the button: that click is
    /// the confirmation `codex.restore = "prompt"` would ask for again.
    pub confirmed: HashSet<TabId>,
}

impl Park {
    /// The preview for `tab`, loading it with `load` the first time.
    pub fn view(
        &mut self,
        tab: TabId,
        load: impl FnOnce() -> Option<String>,
    ) -> Option<&mut FrozenView> {
        self.views
            .entry(tab)
            .or_insert_with(|| {
                load()
                    .as_deref()
                    .and_then(Saved::parse)
                    .map(FrozenView::new)
            })
            .as_mut()
    }

    /// Replace `tab`'s preview with the screen just saved for it.
    pub fn set_view(&mut self, tab: TabId, text: &str) {
        self.views
            .insert(tab, Saved::parse(text).map(FrozenView::new));
    }

    /// `tab` has no saved screen: it shows the note saying so.
    pub fn forget_view(&mut self, tab: TabId) {
        self.views.insert(tab, None);
    }

    /// Forget a closed tab.
    pub fn forget(&mut self, tab: TabId) {
        self.views.remove(&tab);
        self.resuming.remove(&tab);
        self.quiet.remove(&tab);
        self.activity.remove(&tab);
        self.confirmed.remove(&tab);
    }

    /// `tab` was just parked: its agent's end, when the hook for it comes,
    /// is the park.
    pub fn parked(&mut self, tab: TabId, now: Instant) {
        self.quiet.insert(tab, now + QUIET_FOR);
        self.activity.remove(&tab);
        self.resuming.remove(&tab);
    }

    /// Whether a "session ended" for `tab` is the park, and so changes
    /// nothing about the tab's conversation.
    pub fn end_is_quiet(&self, tab: TabId, live: bool, now: Instant) -> bool {
        !live || self.quiet.get(&tab).is_some_and(|until| now < *until)
    }

    pub fn start_resuming(&mut self, tab: TabId, now: Instant) {
        self.resuming.insert(
            tab,
            Resuming {
                since: now,
                started: None,
            },
        );
        // The quiet outlasts a quick resume: the hook for the park can still
        // be on its way, and it is about the conversation now resuming.
    }

    /// A resume that will not happen after all: uncover the tab now.
    pub fn stop_resuming(&mut self, tab: TabId) {
        self.resuming.remove(&tab);
        self.views.remove(&tab);
    }

    /// The agent in a resuming tab has started.
    pub fn agent_started(&mut self, tab: TabId, now: Instant) {
        if let Some(r) = self.resuming.get_mut(&tab) {
            r.started.get_or_insert(now);
        }
    }

    /// Whether `tab` still shows its preview over the terminal. `alt` says
    /// whether the terminal is on the alt screen, where a fullscreen agent
    /// draws; `exited`, whether its shell is gone.
    pub fn covering(&mut self, tab: TabId, alt: bool, exited: bool, now: Instant) -> bool {
        let Some(r) = self.resuming.get_mut(&tab) else {
            return false;
        };
        if alt {
            r.started.get_or_insert(now);
        }
        let done = exited
            || now.duration_since(r.since) >= RESUME_COVER_MAX
            || r.started
                .is_some_and(|at| now.duration_since(at) >= RESUME_SETTLE);
        if done {
            self.resuming.remove(&tab);
            // The preview is of the parked screen; the next park saves anew.
            self.views.remove(&tab);
        }
        !done
    }

    /// When the next change to a resuming tab's cover is due.
    pub fn next_cover_change(&self, now: Instant) -> Option<Duration> {
        self.resuming
            .values()
            .map(|r| {
                let cap = (r.since + RESUME_COVER_MAX).saturating_duration_since(now);
                r.started
                    .map(|at| (at + RESUME_SETTLE).saturating_duration_since(now))
                    .map_or(cap, |s| s.min(cap))
            })
            .min()
    }

    /// Note what has been typed into a live tab, once a sweep.
    pub fn observe(&mut self, tab: TabId, input: u64, now: Instant) {
        let a = self.activity.entry(tab).or_insert(Activity {
            input,
            since: now,
            input_at_turn_end: None,
        });
        if a.input != input {
            a.input = input;
            a.since = now;
        }
    }

    /// `tab`'s agent came to rest: a turn ended, or it started. `input` is
    /// the tab's input count then.
    pub fn turn_ended(&mut self, tab: TabId, input: u64, now: Instant) {
        self.activity.insert(
            tab,
            Activity {
                input,
                since: now,
                input_at_turn_end: Some(input),
            },
        );
    }

    /// Whether `tab` has been idle for `after`, with nothing typed since its
    /// agent's last turn: what parking it by itself waits for.
    pub fn idle_for(&self, tab: TabId, after: Duration, now: Instant) -> bool {
        self.activity.get(&tab).is_some_and(|a| {
            now.duration_since(a.since) >= after && a.input_at_turn_end == Some(a.input)
        })
    }

    /// Drop what is kept for tabs no longer live or parked.
    pub fn retain(&mut self, keep: impl Fn(TabId) -> bool) {
        self.views.retain(|t, _| keep(*t));
        self.resuming.retain(|t, _| keep(*t));
        self.activity.retain(|t, _| keep(*t));
        self.confirmed.retain(|t| keep(*t));
        let now = Instant::now();
        self.quiet.retain(|t, until| keep(*t) && now < *until);
    }
}

/// What the bar under a parked screen says.
pub enum Bar<'a> {
    /// Parked: the button resumes it. `agent` names it ("Claude", "Codex").
    Parked {
        agent: &'a str,
        focus_button: bool,
    },
    Resuming,
}

/// Draw a parked tab into the rest of `ui`: its last screen, grayed, and the
/// bar under it. True when the tab was asked to resume.
pub fn show(
    ui: &mut egui::Ui,
    shared: &mut RenderShared,
    chrome: &Chrome,
    view: Option<&mut FrozenView>,
    bar: Bar<'_>,
) -> bool {
    let rect = ui.available_rect_before_wrap();
    let screen = Rect::from_min_max(rect.min, egui::pos2(rect.max.x, rect.max.y - BAR_H));
    let bar_rect = Rect::from_min_max(egui::pos2(rect.min.x, screen.max.y), rect.max);
    let resume = show_in(ui, screen, bar_rect, shared, chrome, view, bar);
    // The space is taken, with no widget of its own over the button.
    ui.advance_cursor_after_rect(rect);
    resume
}

/// [`show`], drawn over `rect` that something else already holds: a
/// resuming terminal, until its agent has drawn.
pub fn cover(
    ui: &mut egui::Ui,
    rect: Rect,
    shared: &mut RenderShared,
    chrome: &Chrome,
    view: Option<&mut FrozenView>,
) {
    let screen = Rect::from_min_max(rect.min, egui::pos2(rect.max.x, rect.max.y - BAR_H));
    let bar_rect = Rect::from_min_max(egui::pos2(rect.min.x, screen.max.y), rect.max);
    // Over the terminal: it takes no click while covered.
    ui.interact(
        rect,
        ui.scope_id().with("park-cover"),
        Sense::click_and_drag(),
    );
    show_in(ui, screen, bar_rect, shared, chrome, view, Bar::Resuming);
}

fn show_in(
    ui: &mut egui::Ui,
    screen: Rect,
    bar_rect: Rect,
    shared: &mut RenderShared,
    chrome: &Chrome,
    view: Option<&mut FrozenView>,
    bar: Bar<'_>,
) -> bool {
    match view {
        Some(view) => {
            ui.scope_builder(UiBuilder::new().max_rect(screen), |ui| {
                view.show(ui, shared);
            });
        }
        None => {
            let painter = ui.painter_at(screen);
            // As see-through as a live terminal: a solid fill would read as
            // a black hole next to the others.
            painter.rect_filled(screen, 0.0, see_through(shared.theme.bg, shared.opacity));
            painter.text(
                screen.center(),
                Align2::CENTER_CENTER,
                "no screen saved for this conversation yet",
                FontId::proportional(13.0),
                chrome.dim,
            );
        }
    }
    let painter = ui.painter_at(bar_rect);
    painter.rect_filled(bar_rect, 0.0, see_through(chrome.panel, shared.opacity));
    painter.hline(
        bar_rect.x_range(),
        bar_rect.min.y,
        egui::Stroke::new(1.0, chrome.dim.gamma_multiply(0.3)),
    );
    let mut resume = false;
    match bar {
        Bar::Parked {
            agent,
            focus_button,
        } => {
            let galley = ui.painter().layout_no_wrap(
                format!("parked · {agent} is not running"),
                FontId::proportional(13.0),
                chrome.dim,
            );
            let mid = bar_rect.center().y;
            let label_x = bar_rect.min.x + 14.0;
            let label_end = label_x + galley.size().x + 16.0;
            // The button sits in the middle; the label stays left of it, and
            // gives way in a pane too narrow for both.
            let centred = bar_rect.center().x - BUTTON.x / 2.0;
            let label_fits = label_end.max(centred) + BUTTON.x <= bar_rect.max.x - 12.0;
            let x = if label_fits {
                label_end.max(centred)
            } else {
                centred.max(bar_rect.min.x + 6.0)
            };
            if label_fits {
                painter.galley(
                    egui::pos2(label_x, mid - galley.size().y / 2.0),
                    galley,
                    chrome.dim,
                );
            }
            let at = Rect::from_min_size(egui::pos2(x, mid - BUTTON.y / 2.0), BUTTON);
            let response = ui
                .interact(at, ui.auto_id_with("park-resume"), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(format!("Start {agent} again on this conversation (Enter)"));
            // Drawn like the settings button: a faint see-through fill and a
            // thin outline, brighter under the pointer.
            let hovered = response.hovered();
            painter.rect(
                at,
                6.0,
                Color32::from_rgba_unmultiplied(255, 255, 255, if hovered { 22 } else { 10 }),
                Stroke::new(
                    1.0,
                    chrome.dim.gamma_multiply(if hovered { 0.6 } else { 0.35 }),
                ),
                StrokeKind::Inside,
            );
            painter.text(
                at.center(),
                Align2::CENTER_CENTER,
                "resume session",
                FontId::monospace(12.0),
                chrome.fg,
            );
            // Enter resumes: a focused button clicks on it.
            if focus_button
                && !ui.ctx().text_edit_focused()
                && ui.ctx().memory(|m| m.focused().is_none())
            {
                response.request_focus();
            }
            resume = response.clicked();
        }
        Bar::Resuming => {
            ui.scope_builder(
                UiBuilder::new().max_rect(bar_rect.shrink2(Vec2::new(12.0, 6.0))),
                |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.add(egui::Spinner::new().size(14.0).color(chrome.dim));
                        ui.label(egui::RichText::new("resuming…").color(chrome.dim));
                    });
                },
            );
        }
    }
    resume
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_launch_flag_resume_drops_keeps_the_tab_from_parking_by_itself() {
        assert!(survives_resume(None));
        assert!(survives_resume(Some("claude")));
        assert!(survives_resume(Some("claude --resume 1234 --model opus")));
        assert!(!survives_resume(Some("claude --add-dir ../other")));
        assert!(!survives_resume(Some("claude --mcp-config=mcp.json")));
        assert!(!survives_resume(Some(
            "claude --dangerously-skip-permissions"
        )));
    }

    #[test]
    fn only_an_agent_at_rest_with_nothing_behind_it_parks() {
        assert_eq!(parkable(AgentState::Idle, false), Ok(()));
        assert_eq!(parkable(AgentState::DoneUnseen, false), Ok(()));
        assert_eq!(parkable(AgentState::None, false), Ok(()));
        assert_eq!(parkable(AgentState::Busy, false), Err(Blocked::Working));
        assert_eq!(
            parkable(AgentState::NeedsYou, false),
            Err(Blocked::WaitingOnYou)
        );
        assert_eq!(parkable(AgentState::Idle, true), Err(Blocked::Background));
    }

    #[test]
    fn the_end_of_a_parked_agent_is_quiet_for_a_while() {
        let mut park = Park::default();
        let now = Instant::now();
        let tab = TabId(7);
        assert!(!park.end_is_quiet(tab, true, now));
        // A tab with nothing running has no conversation to end.
        assert!(park.end_is_quiet(tab, false, now));
        park.parked(tab, now);
        assert!(park.end_is_quiet(tab, true, now + Duration::from_secs(1)));
        assert!(!park.end_is_quiet(tab, true, now + QUIET_FOR));
        // A resume straight after: the park's own end, arriving late, is
        // still the park's.
        park.parked(tab, now);
        park.start_resuming(tab, now + Duration::from_secs(1));
        assert!(park.end_is_quiet(tab, true, now + Duration::from_secs(2)));
    }

    #[test]
    fn a_resuming_tab_is_covered_until_its_agent_has_drawn() {
        let mut park = Park::default();
        let t0 = Instant::now();
        let tab = TabId(1);
        park.start_resuming(tab, t0);
        assert!(park.covering(tab, false, false, t0 + Duration::from_secs(1)));
        // A fullscreen agent takes the alt screen; the cover lifts a beat later.
        let alt = t0 + Duration::from_secs(2);
        assert!(park.covering(tab, true, false, alt));
        assert!(!park.covering(tab, true, false, alt + RESUME_SETTLE));
        assert!(!park.covering(tab, true, false, alt + RESUME_SETTLE));
    }

    #[test]
    fn a_resume_that_never_draws_uncovers_anyway() {
        let mut park = Park::default();
        let t0 = Instant::now();
        let (slow, gone) = (TabId(1), TabId(2));
        park.start_resuming(slow, t0);
        park.start_resuming(gone, t0);
        assert!(!park.covering(gone, false, true, t0));
        assert!(park.covering(slow, false, false, t0 + Duration::from_secs(5)));
        assert!(!park.covering(slow, false, false, t0 + RESUME_COVER_MAX));
    }

    #[test]
    fn a_hook_saying_the_agent_started_lifts_the_cover() {
        let mut park = Park::default();
        let t0 = Instant::now();
        let tab = TabId(3);
        park.start_resuming(tab, t0);
        park.agent_started(tab, t0 + Duration::from_secs(1));
        assert_eq!(
            park.next_cover_change(t0 + Duration::from_secs(1)),
            Some(RESUME_SETTLE)
        );
        assert!(!park.covering(tab, false, false, t0 + Duration::from_secs(2)));
    }

    #[test]
    fn idle_counts_from_the_turn_ending_with_nothing_typed_since() {
        let mut park = Park::default();
        let t0 = Instant::now();
        let tab = TabId(4);
        let hour = Duration::from_secs(3600);
        park.observe(tab, 5, t0);
        // No turn has ended under watch: what is in the prompt is unknown.
        assert!(!park.idle_for(tab, hour, t0 + hour));
        park.turn_ended(tab, 5, t0);
        park.observe(tab, 5, t0 + Duration::from_secs(60));
        assert!(park.idle_for(tab, hour, t0 + hour));
        assert!(!park.idle_for(tab, hour, t0 + hour - Duration::from_secs(1)));
        // A keystroke after the turn may be a draft: never parked by itself.
        park.observe(tab, 6, t0 + Duration::from_secs(60));
        assert!(!park.idle_for(tab, hour, t0 + hour * 3));
        // The next turn ending starts the clock again, the prompt empty.
        let t1 = t0 + hour * 3;
        park.turn_ended(tab, 6, t1);
        assert!(!park.idle_for(tab, hour, t1 + Duration::from_secs(1)));
        assert!(park.idle_for(tab, hour, t1 + hour));
    }
}
