//! What the program is doing and what each event leads to.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Idle,
    Selecting,
    Countdown,
    Recording,
    Finishing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    Hotkey,
    TrayClick,
    SecondInstance,
    RecordClicked,
    CountdownDone,
    Cancel,
    StopClicked,
    RecorderDone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    None,
    OpenOverlay,
    /// Choose the area used last.
    SameArea,
    CloseOverlay,
    StartCountdown,
    StartRecording,
    StopRecording,
}

pub fn step(state: State, input: Input, countdown: u32) -> (State, Action) {
    use Input as I;
    use State as S;
    match (state, input) {
        (S::Idle, I::Hotkey | I::TrayClick | I::SecondInstance) => (S::Selecting, Action::OpenOverlay),
        (S::Selecting, I::Hotkey) => (S::Selecting, Action::SameArea),
        (S::Selecting, I::Cancel) => (S::Idle, Action::CloseOverlay),
        (S::Selecting, I::RecordClicked) if countdown > 0 => (S::Countdown, Action::StartCountdown),
        (S::Selecting, I::RecordClicked) | (S::Countdown, I::CountdownDone) => (S::Recording, Action::StartRecording),
        (S::Countdown, I::Cancel | I::Hotkey | I::StopClicked) => (S::Idle, Action::None),
        (S::Recording, I::Hotkey | I::StopClicked) => (S::Finishing, Action::StopRecording),
        (S::Recording | S::Finishing, I::RecorderDone) => (S::Idle, Action::None),
        _ => (state, Action::None),
    }
}

#[cfg(test)]
mod tests {
    use super::{Action::*, Input::*, State::*, *};

    #[test]
    fn hotkey_icon_and_second_start_open_the_selection() {
        for i in [Hotkey, TrayClick, SecondInstance] {
            assert_eq!(step(Idle, i, 0), (Selecting, OpenOverlay));
        }
        for i in [TrayClick, SecondInstance] {
            assert_eq!(step(Selecting, i, 0), (Selecting, None));
        }
    }

    #[test]
    fn hotkey_pressed_twice_chooses_the_same_area() {
        assert_eq!(step(Selecting, Hotkey, 0), (Selecting, SameArea));
    }

    #[test]
    fn only_the_hotkey_stops_a_recording() {
        assert_eq!(step(Recording, Hotkey, 0), (Finishing, StopRecording));
        assert_eq!(step(Recording, StopClicked, 0), (Finishing, StopRecording));
        assert_eq!(step(Recording, TrayClick, 0), (Recording, None));
        assert_eq!(step(Recording, SecondInstance, 0), (Recording, None));
        assert_eq!(step(Finishing, Hotkey, 0), (Finishing, None));
    }

    #[test]
    fn recording_starts_at_once_or_after_the_countdown() {
        assert_eq!(step(Selecting, RecordClicked, 0), (Recording, StartRecording));
        assert_eq!(step(Selecting, RecordClicked, 3), (Countdown, StartCountdown));
        assert_eq!(step(Countdown, CountdownDone, 3), (Recording, StartRecording));
    }

    #[test]
    fn everything_leads_back_to_idle() {
        assert_eq!(step(Selecting, Cancel, 0), (Idle, CloseOverlay));
        assert_eq!(step(Countdown, Cancel, 3), (Idle, None));
        assert_eq!(step(Countdown, Hotkey, 3), (Idle, None));
        assert_eq!(step(Recording, RecorderDone, 0), (Idle, None));
        assert_eq!(step(Finishing, RecorderDone, 0), (Idle, None));
        // A countdown that ends after being cancelled starts nothing.
        assert_eq!(step(Idle, CountdownDone, 3), (Idle, None));
    }
}
