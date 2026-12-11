use std::{
    env, fmt, fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use bevy::prelude::Resource;
use serde::{Deserialize, Serialize};
use unicode_width::UnicodeWidthChar;

const NAME_LIMIT: usize = 24;
pub(crate) const PROFILE_LIMIT: usize = 8;

#[derive(Debug)]
pub(crate) enum ProfileError {
    EmptyName,
    DuplicateName,
    RosterFull,
    MissingProfile,
    Io(io::Error),
}

impl fmt::Display for ProfileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyName => f.write_str("请输入用户名。"),
            Self::DuplicateName => f.write_str("此用户名已存在。"),
            Self::RosterFull => f.write_str("玩家名录已满。"),
            Self::MissingProfile => f.write_str("找不到这个玩家。"),
            Self::Io(err) => write!(f, "无法读写玩家存档：{err}"),
        }
    }
}

impl From<io::Error> for ProfileError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

#[derive(PartialEq, Serialize, Deserialize)]
struct Player {
    name: String,
}

#[derive(Default, PartialEq, Serialize, Deserialize)]
struct Roster {
    players: Vec<Player>,
    active: Option<usize>,
}

impl Roster {
    fn locate(&self, name: &str) -> Result<usize, ProfileError> {
        self.players
            .iter()
            .position(|player| player.name.eq_ignore_ascii_case(name))
            .ok_or(ProfileError::MissingProfile)
    }

    fn available(&self, name: &str, except: Option<usize>) -> Result<(), ProfileError> {
        if self.locate(name).is_ok_and(|index| Some(index) != except) {
            return Err(ProfileError::DuplicateName);
        }
        Ok(())
    }

    fn read(path: &Path) -> io::Result<Self> {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e),
        };
        let roster: Self = ron::de::from_bytes(&bytes)
            .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
        let active_valid = match roster.active {
            Some(active) => active < roster.players.len(),
            None => roster.players.is_empty(),
        };

        if !active_valid
            || roster.players.len() > PROFILE_LIMIT
            || roster.players.iter().enumerate().any(|(index, player)| {
                normalize_name(&player.name).ok().as_ref() != Some(&player.name)
                    || roster.locate(&player.name).ok() != Some(index)
            })
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "玩家存档中的名录无效",
            ));
        }
        Ok(roster)
    }
}

fn compare_names(a: &str, b: &str) -> std::cmp::Ordering {
    let folded = |byte: u8| byte.to_ascii_lowercase();
    a.bytes().map(folded).cmp(b.bytes().map(folded))
}

fn name_chars(source: &str) -> impl Iterator<Item = char> + '_ {
    source
        .chars()
        .take_while(|&c| {
            !matches!(
                c,
                '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}'
            )
        })
        .filter(|&c| {
            if c.is_ascii() {
                return c.is_ascii_alphanumeric() || c == ' ';
            }
            // 方向控制符既会改变名录的显示顺序，也可能造成重名。保留组合表情使用的连接符。
            !c.is_control() && !matches!(c, '\u{061c}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
        })
}

// Bevy 的内置过滤器遇到一个非法字符就会拒绝整段粘贴内容。
pub(crate) fn name_input(source: &str, used: usize) -> Option<String> {
    let text = limit_name(name_chars(source), used);
    (!text.is_empty()).then_some(text)
}

// 输入框和存档都按 UTF-16 码元计数。遇到放不下的代理对就停止截取，
// 即使剩余空间能容纳后面的字符，也不跳过当前字符。
fn limit_name(chars: impl Iterator<Item = char>, mut used: usize) -> String {
    chars
        .take_while(|ch| {
            used += ch.len_utf16();
            used <= NAME_LIMIT
        })
        .collect()
}

fn normalize_name(name: &str) -> Result<String, ProfileError> {
    let mut previous = None;
    let chars = name_chars(name)
        .skip_while(|ch| ch.is_whitespace())
        .filter(|&ch| {
            let last = previous.replace(ch);
            ch != ' ' || last != Some(' ')
        });
    let mut result = limit_name(chars, 0);
    result.truncate(result.trim_end().len());

    // 连接符与变体选择符要保留在组合表情中，但不能单独充当玩家名。
    if result.chars().all(|c| {
        c.is_whitespace()
            || c.width().unwrap_or_default() == 0
            || matches!(c, '\u{115f}' | '\u{2800}' | '\u{3164}' | '\u{ffa0}')
    }) {
        return Err(ProfileError::EmptyName);
    }
    Ok(result)
}

#[derive(Resource)]
pub(crate) struct Profiles {
    roster: Roster,
    file: Option<ProfileFile>,
}

struct ProfileFile {
    path: PathBuf,
    _session: fs::File,
}

impl Profiles {
    pub(crate) fn disk() -> io::Result<Self> {
        let root = if cfg!(windows) {
            env::var_os("LOCALAPPDATA").map(PathBuf::from)
        } else {
            env::var_os("XDG_DATA_HOME").map(PathBuf::from).or_else(|| {
                env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share"))
            })
        }
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "找不到玩家数据目录"))?;
        Self::open(root.join("pvz-guro").join("players.ron"))
    }

    fn open(path: PathBuf) -> io::Result<Self> {
        let dir = path.parent().expect("profile directory");
        fs::create_dir_all(dir)?;
        // 整个游戏会话持有同一个锁，进程退出时由系统释放。重复启动无需读取存档。
        let session = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join("session.lock"))?;
        session.try_lock()?;
        Ok(Self {
            roster: Roster::read(&path)?,
            file: Some(ProfileFile {
                path,
                _session: session,
            }),
        })
    }

    pub(crate) fn memory() -> Self {
        Self {
            roster: Roster::default(),
            file: None,
        }
    }

    pub(crate) fn active(&self) -> Option<&str> {
        self.roster
            .active
            .map(|index| self.roster.players[index].name.as_str())
    }

    pub(crate) fn names(&self) -> impl ExactSizeIterator<Item = &str> {
        self.roster
            .players
            .iter()
            .map(|player| player.name.as_str())
    }

    pub(crate) fn roster_names(&self) -> Vec<&str> {
        let active = self.active();
        let mut names: Vec<_> = self.names().collect();
        names.sort_unstable_by(|&a, &b| {
            (Some(a) != active)
                .cmp(&(Some(b) != active))
                .then_with(|| compare_names(a, b))
        });
        names
    }

    pub(crate) fn create(&mut self, name: &str) -> Result<(), ProfileError> {
        let name = normalize_name(name)?;
        self.update(|roster| {
            if roster.players.len() >= PROFILE_LIMIT {
                return Err(ProfileError::RosterFull);
            }
            roster.available(&name, None)?;
            roster.active = Some(roster.players.len());
            roster.players.push(Player { name });
            Ok(true)
        })
    }

    pub(crate) fn select(&mut self, name: &str) -> Result<(), ProfileError> {
        self.update(|roster| {
            let index = roster.locate(name)?;
            Ok(roster.active.replace(index) != Some(index))
        })
    }

    pub(crate) fn rename(&mut self, old: &str, name: &str) -> Result<String, ProfileError> {
        let name = normalize_name(name)?;
        self.update(|roster| {
            let index = roster.locate(old)?;
            roster.available(&name, Some(index))?;
            let current = &mut roster.players[index].name;

            if *current == name {
                return Ok(false);
            }
            current.clone_from(&name);
            Ok(true)
        })?;
        Ok(name)
    }

    pub(crate) fn delete(&mut self, name: &str) -> Result<(), ProfileError> {
        self.update(|roster| {
            let index = roster.locate(name)?;
            roster.players.remove(index);
            roster.active = roster.active.and_then(|active| {
                if active == index {
                    roster
                        .players
                        .iter()
                        .enumerate()
                        .min_by(|(_, a), (_, b)| compare_names(&a.name, &b.name))
                        .map(|(index, _)| index)
                } else {
                    Some(active - usize::from(active > index))
                }
            });
            Ok(true)
        })
    }

    // 编辑前先校验，返回值表示名录是否真的改变。
    fn update(
        &mut self,
        edit: impl FnOnce(&mut Roster) -> Result<bool, ProfileError>,
    ) -> Result<(), ProfileError> {
        let Some(file) = &self.file else {
            return edit(&mut self.roster).map(drop);
        };
        let path = &file.path;
        // 存档被外部替换时拒绝覆盖，写盘失败也不改变当前名录。
        let mut next = Roster::read(path)?;

        if next != self.roster {
            return Err(io::Error::other("玩家存档已被修改，请重新启动游戏。").into());
        }
        if !edit(&mut next)? {
            return Ok(());
        }
        let data = ron::ser::to_string(&next).map_err(io::Error::other)?;
        let pending = path.with_extension("tmp");
        let mut output = fs::File::create(&pending)?;
        output.write_all(data.as_bytes())?;
        output.sync_all()?;
        drop(output);
        fs::rename(pending, path)?;
        self.roster = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        process,
        sync::atomic::{AtomicUsize, Ordering},
    };

    struct TestSave {
        dir: PathBuf,
    }

    impl TestSave {
        fn new() -> Self {
            static SEQ: AtomicUsize = AtomicUsize::new(0);
            let dir = env::temp_dir().join(format!(
                "pvz-guro-profiles-{}-{}",
                process::id(),
                SEQ.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&dir).unwrap();
            Self { dir }
        }

        fn path(&self) -> PathBuf {
            self.dir.join("players.ron")
        }

        fn open(&self) -> Profiles {
            Profiles::open(self.path()).unwrap()
        }
    }

    impl Drop for TestSave {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.dir).unwrap();
        }
    }

    #[test]
    fn exclusive_session() {
        let save = TestSave::new();
        let mut first = save.open();
        first.create("戴夫").unwrap();
        assert!(
            matches!(Profiles::open(save.path()), Err(e) if e.kind() == io::ErrorKind::WouldBlock)
        );
        drop(first);
        assert_eq!(save.open().active(), Some("戴夫"));
    }

    #[test]
    fn direction_marks_do_not_bypass_duplicates() {
        let mut players = Profiles::memory();
        players.create("戴夫").unwrap();

        for mark in ['\u{061c}', '\u{200e}', '\u{202e}', '\u{2066}'] {
            assert!(matches!(
                players.create(&format!("戴{mark}夫")),
                Err(ProfileError::DuplicateName)
            ));
        }
    }

    #[test]
    fn rename_survives_restart() {
        let temp = TestSave::new();
        let mut profiles = Profiles::open(temp.path()).unwrap();
        profiles.create("  戴夫  ").unwrap();
        profiles.create("向日葵").unwrap();
        profiles.select("戴夫").unwrap();
        profiles.rename("戴夫", "疯狂戴夫").unwrap();
        drop(profiles);
        let mut reopened = Profiles::open(temp.path()).unwrap();
        assert_eq!(reopened.active(), Some("疯狂戴夫"));
        reopened.select("向日葵").unwrap();
        assert_eq!(reopened.active(), Some("向日葵"));
    }

    #[test]
    fn unchanged_roster_skips_write() {
        let save = TestSave::new();
        let mut players = save.open();
        players.create("戴夫").unwrap();
        // 先占用临时文件路径，重复选择和原名确认不应触发写入。
        fs::create_dir(save.path().with_extension("tmp")).unwrap();
        players.select("戴夫").unwrap();
        players.rename("戴夫", "戴夫").unwrap();
        drop(players);
        assert_eq!(save.open().active(), Some("戴夫"));
    }

    #[test]
    fn replaced_save_is_preserved() {
        let save = TestSave::new();
        let mut players = save.open();
        players.create("戴夫").unwrap();
        let replacement = ron::ser::to_string(&Roster::default()).unwrap();
        fs::write(save.path(), &replacement).unwrap();
        assert!(players.delete("戴夫").is_err());
        assert_eq!(fs::read_to_string(save.path()).unwrap(), replacement);
        assert_eq!(players.active(), Some("戴夫"));
    }

    #[test]
    fn invalid_edits_preserve_save() {
        let temp = TestSave::new();
        let mut profiles = Profiles::open(temp.path()).unwrap();
        profiles.create("Dave").unwrap();
        profiles.create("Peashooter").unwrap();
        let before = fs::read(temp.path()).unwrap();
        assert!(matches!(
            profiles.create("dave"),
            Err(ProfileError::DuplicateName)
        ));
        assert!(matches!(
            profiles.rename("Peashooter", " DAVE "),
            Err(ProfileError::DuplicateName)
        ));
        assert!(matches!(
            profiles.create("　"),
            Err(ProfileError::EmptyName)
        ));
        assert_eq!(profiles.active(), Some("Peashooter"));
        assert_eq!(before, fs::read(temp.path()).unwrap());
        fs::write(temp.path(), b"damaged").unwrap();
        assert!(profiles.select("Dave").is_err());
        assert_eq!(fs::read(temp.path()).unwrap(), b"damaged");
        assert_eq!(profiles.active(), Some("Peashooter"));
    }

    #[test]
    fn edits_preserve_active_player() {
        let mut profiles = Profiles::memory();

        for name in ["Zomboss", "Peashooter", "dave", "向日葵"] {
            profiles.create(name).unwrap();
        }
        assert_eq!(
            profiles.roster_names(),
            ["向日葵", "dave", "Peashooter", "Zomboss"]
        );
        assert_eq!(profiles.rename("dave", "dave").unwrap(), "dave");
        assert_eq!(profiles.rename("dave", "Dave").unwrap(), "Dave");
        assert_eq!(
            profiles.rename("Zomboss", "  疯狂   戴夫  ").unwrap(),
            "疯狂 戴夫"
        );
        assert!(matches!(
            profiles.create("疯狂  戴夫"),
            Err(ProfileError::DuplicateName)
        ));
        profiles.delete("疯狂 戴夫").unwrap();
        assert_eq!(profiles.active(), Some("向日葵"));
        profiles.delete("向日葵").unwrap();
        assert_eq!(profiles.active(), Some("Dave"));
    }

    #[test]
    fn single_line_names() {
        let mut profiles = Profiles::memory();
        profiles.create("戴夫\n向日葵").unwrap();
        assert_eq!(profiles.active(), Some("戴夫"));
        assert_eq!(
            profiles.rename("戴夫", "向日葵\u{2028}戴夫").unwrap(),
            "向日葵"
        );
    }

    #[test]
    fn invisible_names_are_empty() {
        let mut profiles = Profiles::memory();

        for name in ["\u{200d}", "\u{200c} \u{fe0f}", "\u{200e}\u{202e}"] {
            assert!(matches!(
                profiles.create(name),
                Err(ProfileError::EmptyName)
            ));
        }
        let zombie = "🧟‍♂️";
        profiles.create(zombie).unwrap();
        assert_eq!(profiles.active(), Some(zombie));
    }

    #[test]
    fn load_rejects_invalid_names() {
        let temp = TestSave::new();

        for invalid in [
            r#"(players:[(name:"Dave"),(name:"dave")],active:Some(1))"#,
            r#"(players:[(name:"疯狂  戴夫")],active:Some(0))"#,
            r#"(players:[(name:"戴夫\n向日葵")],active:Some(0))"#,
        ] {
            fs::write(temp.path(), invalid).unwrap();
            assert!(matches!(
                Profiles::open(temp.path()),
                Err(error) if error.kind() == io::ErrorKind::InvalidData
            ));
            assert_eq!(fs::read_to_string(temp.path()).unwrap(), invalid);
        }
    }

    #[test]
    fn utf16_limit_round_trip() {
        let temp = TestSave::new();
        let mut profiles = Profiles::open(temp.path()).unwrap();
        let full = "𠮷".repeat(12);
        profiles.create(&format!("{full}余")).unwrap();
        drop(profiles);
        let mut reopened = Profiles::open(temp.path()).unwrap();
        assert_eq!(reopened.active(), Some(full.as_str()));
        let prefix = "葵".repeat(23);
        reopened.rename(&full, &format!("{prefix}𠮷x")).unwrap();
        drop(reopened);
        assert_eq!(
            Profiles::open(temp.path()).unwrap().active(),
            Some(prefix.as_str())
        );
    }

    #[test]
    fn name_and_roster_limits() {
        let prefix = "葵".repeat(NAME_LIMIT - 1);
        assert_eq!(normalize_name(&format!("{prefix}🌻")).unwrap(), prefix);
        assert_eq!(normalize_name(&format!("{prefix} X")).unwrap(), prefix);
        let mut profiles = Profiles::memory();
        let wide_name = "葵".repeat(25);
        profiles.create(&wide_name).unwrap();
        assert_eq!(
            profiles.active().unwrap().encode_utf16().count(),
            NAME_LIMIT
        );

        for index in 1..PROFILE_LIMIT {
            profiles.create(&index.to_string()).unwrap();
        }
        assert!(matches!(
            profiles.create("戴夫"),
            Err(ProfileError::RosterFull)
        ));
    }
}
