# Desktop widgets: design and interaction spec

Scope: the 11 widgets, their settings sheet and the gallery. Materials, type and radii come from [DESIGN.md](DESIGN.md); motion from [MOTION.md](MOTION.md).

## Rules for every widget
- **One material.** Every card uses the `DesktopWidget` glass. No per-kind card colours. Colour comes from content only: album art, weather glyphs, the accent.
- **One grid.** Padding `16 DIP` (`14` for Small, `12` for Mini). Content is centred or aligned to this grid, and fills the card: no empty lower half.
- **One hierarchy.** A short caption names the content, one large value answers the question, secondary text explains it. Never more than three levels.
- **Quiet controls.** A button is a glyph. Its circle appears on hover and darkens on press. Only one solid accent control per card.
- **Direct manipulation.** What can be dragged is dragged (progress bar), what is shown can be clicked to open its source (cover art opens the player).
- **Empty states** say what is missing and offer the one action that fixes it.
- **Idle stays idle.** A live value repaints once a second at most, only while it changes and the widget is visible.

## Media (Now Playing)
| Size | Content |
|---|---|
| Mini | cover, title, artist, progress, previous / play / next |
| Small | cover, title, artist, progress, previous / play / next |
| Medium wide | cover, title, artist, level bars, progress with times, shuffle / previous / play / next / repeat |
| Medium tall, Large, Extra large | the same with a larger cover (Extra large adds the album) |

- Progress: click or drag to seek; the knob shows on hover and while dragging. Times are `elapsed` and `−remaining`. A live stream shows `LIVE`; a player without seek support shows the bar without a knob.
- Shuffle and repeat show only when the player supports them; on is accent, repeat-one carries a `1`.
- Cover art or title: bring the player window to the front.

## Batteries
One ring per device: this computer first (only with a battery), then connected devices. Green; red at 20% or less; yellow while the computer saves power. A charging ring opens at the top for the bolt. A click on the card opens the battery settings.

| Size | Content |
|---|---|
| Mini | one ring and its percent |
| Small | 2 × 2 rings, free places stay faint |
| Medium wide | four rings with percents |
| Medium tall, Large | list: ring, name, percent; charging or time left and power mode below |

## Clock

Drawing: `clock_card.rs`. Places: `clock_layout` in `state.rs`, shared with hit testing.

- Three modes: clock, timer, stopwatch. The switcher is always there for timer and stopwatch; over the dial it shows on hover. The mouse wheel also steps through the modes.
- The clock is the dial only, with no digital time under it.
- Timer: a ring, the time inside, cancel on the left and start or pause on the right. Ready durations are 1, 5, 10 and 25 minutes on sizes with room. A press on the time opens the wheel picker.
- Stopwatch: lap (reset when stopped) on the left, start or pause on the right, laps on tall and wide sizes.
- A mini card has no buttons: a press on the face starts and pauses.

## Notifications

Drawing: `notif_card.rs`. Places: `notification_rows`.

- One line of title, two lines of text, both end with an ellipsis. A press on a row opens it to the full text, a second press closes it.
- "×" in the header clears all. "×" on a hovered row clears that one.
- Cleared status cards (battery, weather, media, focus) stay hidden until the shell restarts.

## Widget settings

An opaque sheet built from the rows of the main Settings (grouped rows, switches, segmented controls), listing only what acts in the present mode. The live widget is on top (`preview.rs`, shared with the gallery). A screen shorter than 700 DIP shows no preview.

## Editors

The desktop widget toolbar, the TopBar editor and the Spaces grid panels use the opaque `solid_window` colours. The veil of the Spaces grid over the desktop stays see-through.

## Calendar, Notes, Photos

- Calendar: the grid always has six rows. A press on a date rings it and the header shows its date and the distance in days (`+5`, `-3`); a second press or a month change clears it. The wheel turns months.
- Notes: a note with a checklist shows a thin progress bar under its title. The wheel goes to the next note.
- Photos: on hover, a "2 / 5" pill shows the place in the folder. The wheel turns photos.
- Pinned window: unchanged.

