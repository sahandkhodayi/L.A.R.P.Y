//! Original L.A.R.P.Y. companion character rendered natively with Iced Canvas.
//!
//! "Lark", the lantern-archivist: a small hooded desk companion with a diamond
//! crest, visor eyes, fin-wings and an animated core. Every visual state maps to
//! a meaningful, restrained animation driven by application state.

use iced::widget::canvas::{Frame, Geometry, Path, Program, Stroke};
use iced::widget::{canvas, Canvas};
use iced::{border, Color, Element, Length, Point, Rectangle, Renderer, Size, Theme};
use larpy_core::state::AssistantState;

use crate::theme::Tokens;

#[derive(Debug, Clone, Copy)]
pub struct MascotProgram {
    pub state: AssistantState,
    pub phase: f32,
    pub reduced_motion: bool,
    pub tokens: Tokens,
}

fn rgba(color: Color, alpha: f32) -> Color {
    Color::from_rgba(color.r, color.g, color.b, alpha.clamp(0.0, 1.0))
}

fn rounded_stroke(color: Color, width: f32) -> Stroke<'static> {
    Stroke::default()
        .with_color(color)
        .with_width(width)
        .with_line_cap(canvas::LineCap::Round)
        .with_line_join(canvas::LineJoin::Round)
}

pub fn state_focus_color(state: AssistantState, tokens: &Tokens) -> Color {
    match state {
        AssistantState::Idle
        | AssistantState::Thinking
        | AssistantState::Speaking
        | AssistantState::Working => tokens.accent,
        AssistantState::Listening => tokens.blue,
        AssistantState::Error => tokens.error,
        AssistantState::Offline => tokens.faint,
    }
}

pub fn blink_openness(phase: f32, reduced_motion: bool) -> f32 {
    if reduced_motion {
        return 1.0;
    }
    let cycle = phase.rem_euclid(4.2);
    if cycle > 4.0 {
        ((4.2 - cycle) / 0.2).clamp(0.12, 1.0)
    } else {
        1.0
    }
}

impl Program<crate::app::Message> for MascotProgram {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let t = self.tokens;
        let state = self.state;
        let phase = if self.reduced_motion { 0.0 } else { self.phase };
        let focus = state_focus_color(state, &t);
        let dim = matches!(state, AssistantState::Offline);
        let error = matches!(state, AssistantState::Error);
        let shell_fill = if dim { t.surface1 } else { t.surface2 };
        let fin_fill = if dim { t.surface0 } else { t.surface3 };

        let s = bounds.width.min(bounds.height) / 160.0;
        let ox = bounds.x + (bounds.width - 160.0 * s) * 0.5;
        let oy = bounds.y + (bounds.height - 160.0 * s) * 0.5;
        let p = |x: f32, y: f32| Point::new(ox + x * s, oy + y * s);
        let round_rect = |x: f32, y: f32, w: f32, h: f32, r: f32| {
            Path::rounded_rectangle(
                p(x, y),
                Size::new(w * s, h * s),
                border::Radius::from(r * s),
            )
        };
        let stroke = |width: f32| rounded_stroke(focus, width * s);

        // Ground shadow.
        frame.fill(
            &round_rect(46.0, 141.0, 68.0, 9.0, 4.5),
            rgba(Color::BLACK, if dim { 0.18 } else { 0.34 }),
        );

        // Listening pulse rings.
        if state == AssistantState::Listening {
            let pulse = (phase * 2.6).sin() * 0.5 + 0.5;
            for (base, offset, alpha) in [(53.0_f32, 7.0_f32, 0.38_f32), (64.0, 9.0, 0.22)] {
                let radius = (base + pulse * offset) * s;
                let ring = Path::circle(p(80.0, 80.0), radius);
                frame.stroke(
                    &ring,
                    rounded_stroke(rgba(t.blue, alpha * (1.0 - pulse * 0.55)), 1.4 * s),
                );
            }
        }

        // Orbit ring and orbiting dot(s).
        if !dim {
            let orbit = Path::circle(p(80.0, 80.0), 65.0 * s);
            frame.stroke(&orbit, rounded_stroke(rgba(t.border_strong, 0.55), 1.0 * s));
            match state {
                AssistantState::Idle => {
                    let angle = phase * 0.5;
                    let dot = Path::circle(
                        p(80.0 + 65.0 * angle.cos(), 80.0 + 65.0 * angle.sin()),
                        2.4 * s,
                    );
                    frame.fill(&dot, rgba(t.accent, 0.55));
                }
                AssistantState::Thinking => {
                    let angle = phase * 2.4;
                    let dot = Path::circle(
                        p(80.0 + 65.0 * angle.cos(), 80.0 + 65.0 * angle.sin()),
                        2.8 * s,
                    );
                    frame.fill(&dot, t.accent);
                }
                AssistantState::Working => {
                    for index in 0..3 {
                        let angle = phase * 3.0 + index as f32 * 2.094_395;
                        let dot = Path::circle(
                            p(80.0 + 65.0 * angle.cos(), 80.0 + 65.0 * angle.sin()),
                            2.2 * s,
                        );
                        frame.fill(
                            &dot,
                            rgba(t.blue, 0.35 + 0.6 * ((index as f32 + 0.5) / 3.0)),
                        );
                    }
                }
                _ => {}
            }
        }

        // Body bob (breathing).
        let bob = match state {
            AssistantState::Idle
            | AssistantState::Listening
            | AssistantState::Thinking
            | AssistantState::Speaking
            | AssistantState::Working => (phase * 1.6).sin() * 1.4,
            AssistantState::Error | AssistantState::Offline => 0.0,
        };
        frame.push_transform();
        frame.translate(iced::Vector::new(0.0, bob * s));

        // Fin-wings.
        let (left_fin_x, fin_y) = match state {
            AssistantState::Listening => (15.0, 64.0),
            AssistantState::Error => (18.0, 73.0),
            _ => (18.0, 68.0),
        };
        let right_fin_x = 160.0 - left_fin_x - 14.0;
        for x in [left_fin_x, right_fin_x] {
            let fin = round_rect(x, fin_y, 14.0, 29.0, 7.0);
            frame.fill(&fin, fin_fill);
            frame.stroke(
                &fin,
                rounded_stroke(rgba(focus, if dim { 0.18 } else { 0.42 }), 1.2 * s),
            );
        }

        // Antenna crest.
        let stem = Path::line(p(80.0, 29.0), p(80.0, 22.0));
        frame.stroke(&stem, stroke(1.8));
        let crest_center_y = 14.5;
        let crest_path = Path::new(|builder| {
            builder.move_to(p(80.0, crest_center_y - 9.0));
            builder.line_to(p(80.0 + 8.0, crest_center_y));
            builder.line_to(p(80.0, crest_center_y + 9.0));
            builder.line_to(p(80.0 - 8.0, crest_center_y));
            builder.close();
        });
        if !dim {
            frame.fill(
                &Path::circle(p(80.0, crest_center_y), 12.0 * s),
                rgba(focus, if error { 0.12 } else { 0.09 }),
            );
        }
        frame.fill(&crest_path, if dim { t.surface3 } else { focus });
        frame.stroke(&crest_path, rounded_stroke(rgba(t.bg, 0.35), 1.0 * s));

        // Hood/shell.
        let shell = round_rect(33.0, 28.0, 94.0, 104.0, 38.0);
        frame.fill(&shell, shell_fill);
        frame.stroke(
            &shell,
            rounded_stroke(
                rgba(
                    focus,
                    if dim {
                        0.22
                    } else if error {
                        0.9
                    } else {
                        0.5
                    },
                ),
                1.6 * s,
            ),
        );
        // Soft inner sheen.
        let sheen = round_rect(43.0, 37.0, 16.0, 48.0, 8.0);
        frame.fill(&sheen, rgba(Color::WHITE, if dim { 0.015 } else { 0.035 }));

        // Visor.
        let visor = round_rect(44.0, 60.0, 72.0, 34.0, 17.0);
        frame.fill(&visor, if dim { t.surface0 } else { t.code_bg });
        frame.stroke(
            &visor,
            rounded_stroke(rgba(focus, if dim { 0.3 } else { 0.72 }), 1.5 * s),
        );

        // Eyes and visor animations.
        match state {
            AssistantState::Error => {
                for center_x in [66.0_f32, 94.0_f32] {
                    let eye = Path::new(|builder| {
                        builder.move_to(p(center_x - 4.5, 70.5));
                        builder.line_to(p(center_x + 4.5, 83.0));
                        builder.move_to(p(center_x + 4.5, 70.5));
                        builder.line_to(p(center_x - 4.5, 83.0));
                    });
                    frame.stroke(&eye, rounded_stroke(t.error, 2.5 * s));
                }
            }
            AssistantState::Offline => {
                for center_x in [66.0_f32, 94.0_f32] {
                    let lid = Path::line(p(center_x - 4.5, 77.0), p(center_x + 4.5, 77.0));
                    frame.stroke(&lid, rounded_stroke(t.faint, 2.3 * s));
                }
            }
            AssistantState::Listening => {
                for x in [61.5_f32, 89.5_f32] {
                    let eye = round_rect(x, 70.0, 9.0, 14.0, 4.5);
                    frame.fill(&eye, t.accent_soft);
                }
            }
            AssistantState::Thinking => {
                for x in [61.5_f32, 89.5_f32] {
                    let eye = round_rect(x, 71.5, 9.0, 11.0, 4.5);
                    frame.fill(&eye, t.accent_soft);
                }
                let scan_x = 52.0 + phase.rem_euclid(1.0) * 56.0;
                let scan = Path::line(p(scan_x, 66.0), p(scan_x, 88.0));
                frame.stroke(&scan, rounded_stroke(rgba(t.accent, 0.65), 1.4 * s));
            }
            _ => {
                let openness = blink_openness(phase, self.reduced_motion);
                let height = (13.0 * openness).max(1.8);
                let top = 77.5 - height / 2.0;
                for x in [61.5_f32, 89.5_f32] {
                    let eye = round_rect(x, top, 9.0, height, (height / 2.0).min(4.5));
                    frame.fill(&eye, t.accent_soft);
                }
            }
        }

        // Core / activity indicator beneath the visor.
        match state {
            AssistantState::Listening => {
                let mic = round_rect(73.0, 101.5, 14.0, 9.0, 4.5);
                frame.fill(&mic, t.blue);
                let stand = Path::line(p(80.0, 111.0), p(80.0, 114.5));
                frame.stroke(&stand, rounded_stroke(t.blue, 1.8 * s));
                let base = Path::line(p(75.5, 115.5), p(84.5, 115.5));
                frame.stroke(&base, rounded_stroke(t.blue, 1.8 * s));
            }
            AssistantState::Speaking => {
                for index in 0..4 {
                    let x = 66.0 + index as f32 * 7.0;
                    let wave = (phase * 9.0 + index as f32 * 1.3).sin().abs();
                    let height = 6.0 + wave * 15.0;
                    let bar = round_rect(x, 110.0 - height / 2.0, 4.0, height, 2.0);
                    frame.fill(&bar, t.accent);
                }
            }
            AssistantState::Working => {
                for index in 0..3 {
                    let alpha = (phase * 4.0 + index as f32 * 1.1).sin() * 0.5 + 0.5;
                    let dot = Path::circle(p(68.0 + index as f32 * 12.0, 110.0), 2.6 * s);
                    frame.fill(&dot, rgba(t.blue, 0.25 + alpha * 0.7));
                }
            }
            AssistantState::Error => {
                let bang = Path::line(p(80.0, 103.5), p(80.0, 111.5));
                frame.stroke(&bang, rounded_stroke(t.error, 2.4 * s));
                let dot = Path::circle(p(80.0, 116.0), 1.7 * s);
                frame.fill(&dot, t.error);
            }
            AssistantState::Offline => {
                let core = round_rect(68.0, 110.0, 24.0, 4.0, 2.0);
                frame.fill(&core, rgba(t.faint, 0.55));
                let slash = Path::line(p(42.0, 42.0), p(118.0, 118.0));
                frame.stroke(&slash, rounded_stroke(rgba(t.faint, 0.35), 1.4 * s));
            }
            AssistantState::Idle | AssistantState::Thinking => {
                let core = round_rect(68.0, 110.0, 24.0, 4.0, 2.0);
                frame.fill(&core, rgba(focus, 0.36));
            }
        }

        frame.pop_transform();
        vec![frame.into_geometry()]
    }
}

pub fn mascot<'a>(
    state: AssistantState,
    phase: f32,
    reduced_motion: bool,
    tokens: Tokens,
    size: f32,
) -> Element<'a, crate::app::Message> {
    Canvas::new(MascotProgram {
        state,
        phase,
        reduced_motion,
        tokens,
    })
    .width(Length::Fixed(size))
    .height(Length::Fixed(size))
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{tokens, ThemePreset};

    #[test]
    fn mascot_state_colors_and_blink_are_meaningful() {
        let t = tokens(ThemePreset::Midnight);
        assert_eq!(state_focus_color(AssistantState::Listening, &t), t.blue);
        assert_eq!(state_focus_color(AssistantState::Error, &t), t.error);
        assert_eq!(state_focus_color(AssistantState::Offline, &t), t.faint);
        assert_eq!(blink_openness(0.0, true), 1.0);
        assert_eq!(blink_openness(0.0, false), 1.0);
        assert!(blink_openness(4.1, false) < 1.0);
        assert!(blink_openness(4.1, true) == 1.0);
    }
}
