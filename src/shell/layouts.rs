//! System navigation and gestures always see the physical buttons. Only
//! published game samples and the one-tick tap mask are transformed.
use super::*;
use library::{Assignment, Layout};

pub(super) fn apply(pads: &mut [u8], layouts: &[Layout; 4]) -> [u16; 4] {
    let mut taps = [0; 4];
    for (n, pad) in pads
        .as_chunks_mut::<{ input::GAMEPAD_BYTES }>()
        .0
        .iter_mut()
        .take(4)
        .enumerate()
    {
        if pad[68] == 0 {
            continue;
        }
        let original = *pad;
        let l = layouts[n];
        for stick in 0..2 {
            let src = 80 + (stick ^ usize::from(l.swap)) * 16;
            let dst = 80 + stick * 16;
            pad[dst..dst + 16].copy_from_slice(&original[src..src + 16]);
            if l.invert[stick] {
                pad[dst + 15] ^= 128;
            }
        }
        pad[112..].fill(0);
        for (button, &output) in l.buttons.iter().enumerate() {
            if output >= 16 {
                continue;
            }
            let src = 112 + button * 16;
            let dst = 112 + usize::from(output) * 16;
            if (8..=9).contains(&button) && original[src] != 0 {
                taps[n] |= 1 << output;
            }
            let value = |b: &[u8], at| f64::from_le_bytes(b[at + 8..at + 16].try_into().unwrap());
            if value(&original, src) > value(pad, dst) {
                pad[dst..dst + 16].copy_from_slice(&original[src..src + 16]);
            }
        }
    }
    taps
}

impl Nav {
    pub(super) fn layouts(&mut self, ui: &mut Ui, s: &mut Settings, t: &T) {
        let mut open = self.editing_layout;
        self.toggle(ui, &t["padLayout"], &mut open);
        self.editing_layout = open;
        if !open {
            return;
        }
        let mut port = self.port;
        self.choice(ui, &t["padPort"], &["1", "2", "3", "4"], &mut port);
        self.port = port;
        let mut names = vec![t["padAuto"].as_str(), t["padGuest"].as_str()];
        names.extend(s.players.iter().map(|p| p.name.as_str()));
        let mut n = match s.pads.port[port] {
            Assignment::Auto => 0,
            _ => s.owner(port).map_or(1, |n| n + 2),
        };
        self.choice(ui, &t["player"], &names, &mut n);
        s.pads.port[port] = match n {
            0 => Assignment::Auto,
            1 => Assignment::Guest,
            _ => Assignment::Player(s.players[n - 2].slot),
        };
        let layout = match s.owner(port) {
            Some(i) => {
                self.section(ui, &s.players[i].name);
                if s.locked() && i != s.current {
                    return;
                }
                &mut s.players[i].layout
            }
            None => {
                self.section(ui, &t["padGuest"]);
                &mut s.pads.guests[port]
            }
        };
        let names = [
            "A",
            "B",
            "X",
            "Y",
            "LB",
            "RB",
            "LT",
            "RT",
            "Select",
            "Start",
            "L3",
            "R3",
            "↑",
            "↓",
            "←",
            "→",
            &t["padOff"],
        ];
        let mut b = self.button;
        self.choice(ui, &t["padPhysical"], &names[..16], &mut b);
        self.button = b;
        let mut dst = usize::from(layout.buttons[b]);
        self.choice(ui, &t["padLogical"], &names, &mut dst);
        layout.buttons[b] = dst as u8;
        self.toggle(ui, &t["padSwap"], &mut layout.swap);
        self.toggle(ui, &t["padLeft"], &mut layout.invert[0]);
        self.toggle(ui, &t["padRight"], &mut layout.invert[1]);
        if self.press(ui, &t["padReset"]) {
            *layout = Layout::default();
        }
    }
}
#[test]
fn taps_axes_and_duplicates() {
    let mut pads = [0; input::GAMEPAD_BYTES];
    pads[68] = 1;
    pads[104..112].copy_from_slice(&0.25f64.to_le_bytes());
    for (i, v) in [(6, 0.75f64), (7, 0.5), (8, 1.), (9, 1.)] {
        pads[112 + i * 16] = 1;
        pads[120 + i * 16..128 + i * 16].copy_from_slice(&v.to_le_bytes());
    }
    let mut l = [Layout::default(); 4];
    l[0].swap = true;
    l[0].invert[0] = true;
    l[0].buttons[6] = 2;
    l[0].buttons[7] = 2;
    l[0].buttons[8] = 0;
    l[0].buttons[9] = 16;
    assert_eq!(apply(&mut pads, &l), [1, 0, 0, 0]);
    assert_eq!(pads[88..96], (-0.25f64).to_le_bytes());
    assert_eq!(pads[152..160], 0.75f64.to_le_bytes());
    assert_eq!(pads[112], 1);
    assert_eq!(pads[256], 0);
}

#[test]
fn assignment_lifetime_and_primary_saves() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut s = Settings::load(dir.path())?;
    let primary = s.player().slot;
    s.players[0].layout.swap = true;
    s.pads.port[1] = Assignment::Player(primary);
    s.pads.guests[2].invert[1] = true;
    s.pads.port[0] = Assignment::Guest;
    assert!(!s.layouts()[0].swap && s.layouts()[1].swap && s.layouts()[2].invert[1]);
    assert_eq!(primary, s.player().slot);
    s.save(dir.path())?;
    let loaded = Settings::load(dir.path())?;
    assert!(loaded.layouts()[0].swap);
    assert_eq!(loaded.layouts()[1..], [Layout::default(); 3]);
    Ok(())
}
