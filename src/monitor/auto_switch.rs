use crate::monitor::picture::{PROFILE_MOVIE, PROFILE_VALORANT};
use crate::win32::{
    CreateToolhelp32Snapshot, OwnedHandle, Process32FirstW, Process32NextW, DWORD,
    INVALID_HANDLE_VALUE, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};

const GAME_PROCESSES: [&str; 1] = ["valorant-win64-shipping.exe"];
const PLAYER_PROCESSES: [&str; 8] = [
    "vlc.exe",
    "mpv.exe",
    "mpvnet.exe",
    "mpc-hc64.exe",
    "mpc-be64.exe",
    "potplayermini64.exe",
    "microsoft.media.player.exe",
    "video.ui.exe",
];

pub fn profile_for<'a>(names: impl Iterator<Item = &'a str>) -> Option<usize> {
    let mut player_running = false;
    for name in names {
        let lower = name.to_ascii_lowercase();
        if GAME_PROCESSES.contains(&lower.as_str()) {
            return Some(PROFILE_VALORANT);
        }
        player_running |= PLAYER_PROCESSES.contains(&lower.as_str());
    }
    player_running.then_some(PROFILE_MOVIE)
}

pub fn running_profile() -> Result<Option<usize>, String> {
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err("Không đọc được danh sách ứng dụng đang chạy".into());
    }
    let snapshot = OwnedHandle(snapshot);
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dw_size = std::mem::size_of::<PROCESSENTRY32W>() as DWORD;
    let mut names = Vec::new();
    let mut more = unsafe { Process32FirstW(snapshot.0, &mut entry) } != 0;
    while more {
        let len = entry
            .sz_exe_file
            .iter()
            .position(|c| *c == 0)
            .unwrap_or(entry.sz_exe_file.len());
        names.push(String::from_utf16_lossy(&entry.sz_exe_file[..len]));
        more = unsafe { Process32NextW(snapshot.0, &mut entry) } != 0;
    }
    if names.is_empty() {
        return Err("Danh sách ứng dụng đang chạy bị trống".into());
    }
    Ok(profile_for(names.iter().map(String::as_str)))
}

#[derive(Debug, Default)]
pub struct AutoSwitch {
    engaged: Option<usize>,
    return_to: Option<usize>,
}

impl AutoSwitch {
    pub fn step(&mut self, running: Option<usize>, active: usize, unsaved: bool) -> Option<usize> {
        if running == self.engaged || unsaved {
            return None;
        }
        let target = match running {
            Some(profile) => {
                self.return_to.get_or_insert(active);
                Some(profile)
            }
            None => {
                let previous = self.return_to.take();
                previous.filter(|_| self.engaged == Some(active))
            }
        };
        self.engaged = running;
        target.filter(|profile| *profile != active)
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn profile_removed(&mut self, removed: usize) {
        self.return_to = self
            .return_to
            .filter(|profile| *profile != removed)
            .map(|profile| profile - usize::from(profile > removed));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitor::picture::PROFILE_DAILY;

    #[test]
    fn test_game_wins_over_a_player_and_other_apps_are_ignored() {
        assert_eq!(
            profile_for(["explorer.exe", "chrome.exe"].into_iter()),
            None
        );
        assert_eq!(profile_for(["VLC.exe"].into_iter()), Some(PROFILE_MOVIE));
        assert_eq!(
            profile_for(["vlc.exe", "VALORANT-Win64-Shipping.exe"].into_iter()),
            Some(PROFILE_VALORANT)
        );
        assert_eq!(profile_for(["valorant.exe"].into_iter()), None);
    }

    #[test]
    fn test_removing_a_profile_keeps_the_way_back_correct() {
        let game = Some(PROFILE_VALORANT);
        for (before, removed, expected) in [(3, 2, Some(2)), (2, 2, None), (2, 3, Some(2))] {
            let mut auto = AutoSwitch::default();
            assert_eq!(auto.step(game, before, false), game);
            auto.profile_removed(removed);
            assert_eq!(auto.step(None, PROFILE_VALORANT, false), expected);
        }
    }

    #[test]
    fn test_opening_and_closing_the_game_returns_to_the_previous_profile() {
        let mut auto = AutoSwitch::default();
        let game = Some(PROFILE_VALORANT);
        assert_eq!(auto.step(None, PROFILE_DAILY, false), None);
        assert_eq!(auto.step(game, PROFILE_DAILY, false), game);
        assert_eq!(auto.step(game, PROFILE_VALORANT, false), None);
        assert_eq!(auto.step(None, PROFILE_VALORANT, true), None);
        assert_eq!(
            auto.step(None, PROFILE_VALORANT, false),
            Some(PROFILE_DAILY)
        );
        assert_eq!(auto.step(None, PROFILE_DAILY, false), None);
    }

    #[test]
    fn test_a_manual_choice_during_the_game_is_respected() {
        let mut auto = AutoSwitch::default();
        auto.step(Some(PROFILE_VALORANT), PROFILE_DAILY, false);
        assert_eq!(
            auto.step(Some(PROFILE_VALORANT), PROFILE_MOVIE, false),
            None
        );
        assert_eq!(auto.step(None, PROFILE_MOVIE, false), None);
    }

    #[test]
    fn test_moving_from_player_to_game_still_returns_to_the_first_profile() {
        let mut auto = AutoSwitch::default();
        auto.step(Some(PROFILE_MOVIE), PROFILE_DAILY, false);
        assert_eq!(
            auto.step(Some(PROFILE_VALORANT), PROFILE_MOVIE, false),
            Some(PROFILE_VALORANT)
        );
        assert_eq!(
            auto.step(None, PROFILE_VALORANT, false),
            Some(PROFILE_DAILY)
        );
    }

    #[test]
    fn test_running_process_list_is_readable() {
        assert!(running_profile().is_ok());
        assert_eq!(std::mem::size_of::<PROCESSENTRY32W>(), 568);
    }
}
