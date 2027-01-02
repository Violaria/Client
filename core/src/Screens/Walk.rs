//! Moves to a screen that absolute positions do not span, such as a second
//! monitor of a Windows desktop. Pointer acceleration makes a distance depend
//! on the size of a move, so only three fixed sizes are ever sent. Each then
//! has one distance, which calibration measures.
use ArmillaryProtocol::{ScreenSide, ScreenWalk, ScreenWalkPoint};
use std::{iter::repeat_n, time::Duration};

const Far: i16 = 127;
/// Far moves that reach the end of any desktop from the edge of one monitor.
const Push: usize = 60;
const Large: i16 = 30;
const Small: i16 = 4;
/// A receiver polls its mouse every few milliseconds. Faster moves get lost.
pub(super) const Pace: Duration = Duration::from_millis(10);
/// Windows takes a move soon after a faster one as being as fast, which makes
/// it longer than measured. This long after the last move it does not.
pub(super) const Calm: Duration = Duration::from_millis(250);
pub(super) const Whole: f64 = 1_000_000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Go {
    /// A position on the span absolute positions have.
    To(u32, u32),
    By(i16, i16),
    /// Time for the pointer to lose its speed before smaller moves.
    Rest,
}
/// The way from the anchor to the end of the desktop and back to the entry.
pub(super) fn Route(
    Anchor: &ScreenWalkPoint,
    Toward: &ScreenSide,
    Back: u64,
    Range: u32,
) -> Vec<Go> {
    let (X, Y) = match Toward {
        ScreenSide::Right => (1, 0),
        ScreenSide::Left => (-1, 0),
        ScreenSide::Down => (0, 1),
        ScreenSide::Up => (0, -1),
    };
    let Scale = |Part: u64| (Part as f64 / Whole * f64::from(Range)).round() as u32;
    let mut Moves = vec![Go::To(Scale(Anchor.X), Scale(Anchor.Y))];
    Moves.extend(repeat_n(Go::By(X * Far, Y * Far), Push));
    Moves.push(Go::Rest);
    Moves.extend(repeat_n(Go::By(-X * Large, -Y * Large), Back as usize));
    Moves
}

/// Where the pointer stands, as coarse and fine moves from the entry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Stand {
    pub(super) X: (i32, i32),
    pub(super) Y: (i32, i32),
}
impl Stand {
    /// The stand closest to a place given as fractions of the picture.
    pub(super) fn Nearest(Walk: &ScreenWalk, (X, Y): (f64, f64)) -> Self {
        let Axis = |At: f64, Entry: u64, Coarse: u64, Fine: u64| {
            let Away = At * Whole - Entry as f64;
            // A move past an edge of the screen could be cut short there.
            let Inside =
                |Count: f64| (0.0..Whole).contains(&(Entry as f64 + Count * Coarse as f64));
            let Exact = Away / Coarse as f64;
            let Most = if Inside(Exact.round()) {
                Exact.round()
            } else {
                Exact.trunc()
            };
            let Rest = ((Away - Most * Coarse as f64) / Fine as f64).round();
            (Most as i32, Rest as i32)
        };
        Self {
            X: Axis(X, Walk.Entry.X, Walk.Coarse.X, Walk.Fine.X),
            Y: Axis(Y, Walk.Entry.Y, Walk.Coarse.Y, Walk.Fine.Y),
        }
    }
    /// The moves from a place the pointer rests at. The system gives a coarse
    /// move after a fine one the mean of both speeds, however long the rest was.
    /// Fine moves make up for what the first one lacks.
    pub(super) fn Onward(mut self, Walk: &ScreenWalk, To: Self) -> Vec<Go> {
        let Lacks = |Coarse: u64, Fine: u64| {
            let Alike = Fine as f64 * f64::from(Large) / f64::from(Small);
            ((Coarse as f64 - Alike) / 2.0 / Fine as f64).round() as i32
        };
        let (Across, Down) = (To.X.0 - self.X.0, To.Y.0 - self.Y.0);
        if (self.X.1, self.Y.1) != (0, 0) {
            if Across != 0 {
                self.X.1 -= Across.signum() * Lacks(Walk.Coarse.X, Walk.Fine.X);
            } else {
                self.Y.1 -= Down.signum() * Lacks(Walk.Coarse.Y, Walk.Fine.Y);
            }
        }
        self.Moves(To)
    }
    /// One axis after the other: a diagonal move would have another distance.
    /// The fine moves come last, after a rest.
    pub(super) fn Moves(self, To: Self) -> Vec<Go> {
        let Along = |Count: i32, Size: i16, Across: bool| {
            let Step = Size * Count.signum() as i16;
            let Move = if Across {
                Go::By(Step, 0)
            } else {
                Go::By(0, Step)
            };
            repeat_n(Move, Count.unsigned_abs() as usize)
        };
        let Fine = (To.X.1 - self.X.1, To.Y.1 - self.Y.1);
        let Rest = (Fine != (0, 0)).then_some(Go::Rest);
        Along(To.X.0 - self.X.0, Large, true)
            .chain(Along(To.Y.0 - self.Y.0, Large, false))
            .chain(Rest)
            .chain(Along(Fine.0, Small, true))
            .chain(Along(Fine.1, Small, false))
            .collect()
    }
}

#[cfg(test)]
mod Tests {
    use super::*;
    use ArmillaryProtocol::ScreenWalkStride;

    /// Windows with its pointer precision on, after a fine move, in millionths.
    fn Travelled(Moves: &[Go], Walk: &ScreenWalk) -> (f64, f64) {
        let (mut At, mut Fast) = ((0.0, 0.0), false);
        for Move in Moves {
            let Go::By(X, Y) = *Move else { continue };
            let (Count, Coarse, Fine) = if Y == 0 {
                (X, Walk.Coarse.X, Walk.Fine.X)
            } else {
                (Y, Walk.Coarse.Y, Walk.Fine.Y)
            };
            let Full = Coarse as f64 / f64::from(Large);
            let Slow = Fine as f64 / f64::from(Small);
            let Was = std::mem::replace(&mut Fast, Count.abs() == Large);
            let Speed = match (Fast, Was) {
                (true, true) => Full,
                (true, false) => f64::midpoint(Full, Slow),
                _ => Slow,
            };
            let Along = if Y == 0 { &mut At.0 } else { &mut At.1 };
            *Along += f64::from(Count) * Speed;
        }
        At
    }
    #[test]
    fn AMoveFromAPlaceReachedInSmallStepsIsNotShort() {
        let Point = |X, Y| ScreenWalkPoint { X, Y };
        let Walk = ScreenWalk {
            Anchor: Point(1_000_000, 100_000),
            Toward: ScreenSide::Right,
            Back: 15,
            Entry: Point(535_966, 203_505),
            Coarse: ScreenWalkStride {
                X: 30_975,
                Y: 54_508,
            },
            Fine: ScreenWalkStride { X: 1_563, Y: 2_738 },
        };
        for (Start, End) in [
            ((0.19, 0.34), (0.57, 0.34)),
            ((0.77, 0.17), (0.32, 0.45)),
            ((0.26, 0.14), (0.26, 0.79)),
        ] {
            let Moves = Stand::Nearest(&Walk, Start).Onward(&Walk, Stand::Nearest(&Walk, End));
            let Gone = Travelled(&Moves, &Walk);
            let Off = (
                Gone.0 - (End.0 - Start.0) * Whole,
                Gone.1 - (End.1 - Start.1) * Whole,
            );
            // Three pixels of a screen 1920 wide and 1080 high.
            assert!(Off.0.abs() < 1600.0 && Off.1.abs() < 2800.0, "{Off:?}");
        }
    }
}
