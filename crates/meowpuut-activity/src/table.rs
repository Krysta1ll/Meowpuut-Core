//! App identifier → category.
//!
//! An identifier is what the desk-pet shell already has for the foreground
//! app: the macOS bundle id (`com.microsoft.VSCode`) or the Windows image name
//! (`Code.exe`). A Windows shell may pass the full image path instead; then only
//! the last component is matched against the table, and the directories are
//! checked for a few game-store folders (`\steamapps\common\` …). Identifiers
//! are compared case-insensitively, used for one lookup and dropped: nothing
//! here keeps them, and the ledger has no room for them.
//!
//! Order (the design of ActivityWatch's rules: user rules first, then the most
//! specific built-in rule; the data is our own, written for this table):
//!
//! 1. The user's rules ([`Rule`]): exact identifier → category or hidden, in
//!    the order given; the first match wins.
//! 2. The built-in exact table ([`EXACT`]).
//! 3. The built-in patterns ([`PATTERNS`]): prefix and suffix rules on the
//!    identifier and folder markers on a path. The highest priority wins, then
//!    the longest pattern, then the earlier one.
//! 4. Anything else is [`Category::Other`].

use crate::{Category, Target};

use Category::{Chat, Code, Design, Game, Learn, Media, Office, Web, Write};

/// One user override: an identifier (bundle id or exe name, any case) and
/// where its time goes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Rule<'a> {
    pub id: &'a str,
    pub target: Target,
}

/// How a pattern matches.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Match {
    /// The identifier (last path component, lowercase) starts with it.
    Prefix,
    /// The identifier ends with it.
    Suffix,
    /// The full path, lowercase with `\` as separator, contains it.
    Folder,
}

/// A built-in pattern.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Pattern {
    pub how: Match,
    pub text: &'static str,
    pub category: Category,
    /// Higher wins.
    pub priority: u8,
}

const fn p(text: &'static str, category: Category) -> Pattern {
    Pattern { how: Match::Prefix, text, category, priority: 10 }
}

/// Built-in patterns (lowercase).
pub const PATTERNS: &[Pattern] = &[
    // Families of macOS bundle ids.
    p("com.literatureandlatte.scrivener", Write),
    p("com.microsoft.vscode", Code),
    p("com.apple.dt.", Code),
    p("com.jetbrains.", Code),
    p("com.sublimetext.", Code),
    p("dev.warp.", Code),
    p("dev.zed.", Code),
    p("com.unity3d.", Code),
    p("com.adobe.photoshop", Design),
    p("com.adobe.aftereffects", Design),
    p("com.adobe.premierepro", Design),
    p("com.adobe.lightroom", Design),
    p("com.seriflabs.", Design),
    p("com.pixelmatorteam.", Design),
    p("com.blackmagic-design.", Design),
    p("org.gimp.", Design),
    p("com.autodesk.", Design),
    p("com.sketchup.", Design),
    p("com.apple.safari", Web),
    p("com.google.chrome", Web),
    p("org.mozilla.firefox", Web),
    p("org.mozilla.nightly", Web),
    p("com.microsoft.edgemac", Web),
    p("com.brave.browser", Web),
    p("com.operasoftware.", Web),
    p("com.microsoft.teams", Chat),
    p("com.valvesoftware.", Game),
    p("com.epicgames.", Game),
    // Games built with Unity name their bundles `unity.<studio>.<game>`.
    p("unity.", Game),
    p("com.riotgames.", Game),
    p("com.blizzard.", Game),
    p("com.mihoyo.", Game),
    p("com.hoyoverse.", Game),
    p("com.feralinteractive.", Game),
    p("com.aspyr.", Game),
    p("com.adobe.acrobat", Office),
    p("com.omnigroup.omnifocus", Office),
    // Windows image names.
    p("gimp-", Design),
    p("ableton live", Design),
    // Unreal Engine games ship as `<Game>-Win64-Shipping.exe` (Xbox PC builds: WinGDK).
    Pattern { how: Match::Suffix, text: "-win64-shipping.exe", category: Game, priority: 20 },
    Pattern { how: Match::Suffix, text: "-wingdk-shipping.exe", category: Game, priority: 20 },
    // Game-store folders, when the shell passes a path.
    Pattern { how: Match::Folder, text: "\\steamapps\\common\\", category: Game, priority: 30 },
    Pattern { how: Match::Folder, text: "\\epic games\\", category: Game, priority: 30 },
    Pattern { how: Match::Folder, text: "\\riot games\\", category: Game, priority: 30 },
    Pattern { how: Match::Folder, text: "\\xboxgames\\", category: Game, priority: 30 },
    Pattern { how: Match::Folder, text: "\\wegameapps\\", category: Game, priority: 30 },
];

/// Built-in exact identifiers (lowercase), grouped by category: macOS bundle
/// ids, then Windows image names.
pub const EXACT: &[(&str, Category)] = &[
    // 寫作
    ("com.microsoft.word", Write),
    ("com.apple.iwork.pages", Write),
    ("com.apple.textedit", Write),
    ("com.apple.notes", Write),
    ("md.obsidian", Write),
    ("notion.id", Write),
    ("com.ulyssesapp.mac", Write),
    ("pro.writer.mac", Write),
    ("abnerworks.typora", Write),
    ("net.shinyfrog.bear", Write),
    ("com.evernote.evernote", Write),
    ("com.yinxiang.mac", Write),
    ("com.microsoft.onenote.mac", Write),
    ("com.logseq.logseq", Write),
    ("com.lukilabs.lukiapp", Write),
    ("com.zettlr.app", Write),
    ("net.cozic.joplin-desktop", Write),
    ("winword.exe", Write),
    ("notepad.exe", Write),
    ("wordpad.exe", Write),
    ("obsidian.exe", Write),
    ("notion.exe", Write),
    ("typora.exe", Write),
    ("scrivener.exe", Write),
    ("onenote.exe", Write),
    ("evernote.exe", Write),
    ("logseq.exe", Write),
    ("joplin.exe", Write),
    ("siyuan.exe", Write),
    ("youdaonote.exe", Write),
    ("marktext.exe", Write),
    // 程式
    ("com.microsoft.vscode", Code),
    ("com.apple.dt.xcode", Code),
    ("com.apple.terminal", Code),
    ("com.apple.scripteditor2", Code),
    ("com.googlecode.iterm2", Code),
    ("com.github.githubclient", Code),
    ("com.todesktop.230313mzl4w4u92", Code),
    ("com.exafunction.windsurf", Code),
    ("com.panic.nova", Code),
    ("com.barebones.bbedit", Code),
    ("org.vim.macvim", Code),
    ("org.gnu.emacs", Code),
    ("com.postmanlabs.mac", Code),
    ("com.docker.docker", Code),
    ("com.epicgames.unrealengine", Code),
    ("com.mitchellh.ghostty", Code),
    ("net.kovidgoyal.kitty", Code),
    ("org.alacritty", Code),
    ("com.sequel-ace.sequel-ace", Code),
    ("com.tinyapp.tableplus", Code),
    ("com.google.android.studio", Code),
    ("com.torusknot.sourcetreenotmas", Code),
    ("com.rstudio.desktop", Code),
    ("io.dcloud.hbuilderx", Code),
    ("com.tencent.webplusdevtools", Code),
    ("code.exe", Code),
    ("code - insiders.exe", Code),
    ("cursor.exe", Code),
    ("windsurf.exe", Code),
    ("trae.exe", Code),
    ("zed.exe", Code),
    ("devenv.exe", Code),
    ("idea64.exe", Code),
    ("pycharm64.exe", Code),
    ("webstorm64.exe", Code),
    ("clion64.exe", Code),
    ("goland64.exe", Code),
    ("rider64.exe", Code),
    ("phpstorm64.exe", Code),
    ("datagrip64.exe", Code),
    ("rustrover64.exe", Code),
    ("studio64.exe", Code),
    ("sublime_text.exe", Code),
    ("notepad++.exe", Code),
    ("gvim.exe", Code),
    ("runemacs.exe", Code),
    ("windowsterminal.exe", Code),
    ("cmd.exe", Code),
    ("powershell.exe", Code),
    ("pwsh.exe", Code),
    ("mintty.exe", Code),
    ("githubdesktop.exe", Code),
    ("sourcetree.exe", Code),
    ("postman.exe", Code),
    ("docker desktop.exe", Code),
    ("unity.exe", Code),
    ("unity hub.exe", Code),
    ("unrealeditor.exe", Code),
    ("rstudio.exe", Code),
    ("hbuilderx.exe", Code),
    ("wechatdevtools.exe", Code),
    // 設計
    ("com.figma.desktop", Design),
    ("com.bohemiancoding.sketch3", Design),
    ("com.adobe.illustrator", Design),
    ("com.adobe.indesign", Design),
    ("com.adobe.xd", Design),
    ("com.apple.finalcut", Design),
    ("com.apple.motionapp", Design),
    ("com.apple.imovieapp", Design),
    ("com.apple.garageband10", Design),
    ("com.apple.logic10", Design),
    ("org.blenderfoundation.blender", Design),
    ("net.maxon.cinema4d", Design),
    ("com.lemon.lvpro", Design),
    ("com.lemon.lvoverseas", Design),
    ("com.canva.canvadesktop", Design),
    ("org.inkscape.inkscape", Design),
    ("org.kde.krita", Design),
    ("figma.exe", Design),
    ("photoshop.exe", Design),
    ("illustrator.exe", Design),
    ("indesign.exe", Design),
    ("afterfx.exe", Design),
    ("adobe premiere pro.exe", Design),
    ("lightroom.exe", Design),
    ("xd.exe", Design),
    ("blender.exe", Design),
    ("resolve.exe", Design),
    ("krita.exe", Design),
    ("inkscape.exe", Design),
    ("cinema 4d.exe", Design),
    ("acad.exe", Design),
    ("maya.exe", Design),
    ("3dsmax.exe", Design),
    ("sketchup.exe", Design),
    ("jianyingpro.exe", Design),
    ("capcut.exe", Design),
    ("canva.exe", Design),
    ("clipstudiopaint.exe", Design),
    ("sai2.exe", Design),
    ("aseprite.exe", Design),
    ("zbrush.exe", Design),
    ("fl64.exe", Design),
    // 瀏覽
    ("company.thebrowser.browser", Web),
    ("com.vivaldi.vivaldi", Web),
    ("org.chromium.chromium", Web),
    ("com.kagi.kagimacos", Web),
    ("app.zen-browser.zen", Web),
    ("com.duckduckgo.macos.browser", Web),
    ("chrome.exe", Web),
    ("msedge.exe", Web),
    ("firefox.exe", Web),
    ("brave.exe", Web),
    ("opera.exe", Web),
    ("vivaldi.exe", Web),
    ("arc.exe", Web),
    ("chromium.exe", Web),
    ("zen.exe", Web),
    ("iexplore.exe", Web),
    ("360se.exe", Web),
    ("360chrome.exe", Web),
    ("qqbrowser.exe", Web),
    ("sogouexplorer.exe", Web),
    ("2345explorer.exe", Web),
    ("liebao.exe", Web),
    ("quark.exe", Web),
    // 通訊
    ("com.tencent.xinwechat", Chat),
    ("com.tencent.qq", Chat),
    ("com.tencent.weworkmac", Chat),
    ("com.tencent.meeting", Chat),
    ("com.alibaba.dingtalkmac", Chat),
    ("com.bytedance.macos.feishu", Chat),
    ("ru.keepcoder.telegram", Chat),
    ("org.telegram.desktop", Chat),
    ("com.hnc.discord", Chat),
    ("com.tinyspeck.slackmacgap", Chat),
    ("net.whatsapp.whatsapp", Chat),
    ("jp.naver.line.mac", Chat),
    ("com.apple.mobilesms", Chat),
    ("com.apple.facetime", Chat),
    ("us.zoom.xos", Chat),
    ("com.skype.skype", Chat),
    ("org.whispersystems.signal-desktop", Chat),
    ("com.kakao.kakaotalkmac", Chat),
    ("com.facebook.archon", Chat),
    ("im.riot.app", Chat),
    ("wechat.exe", Chat),
    ("weixin.exe", Chat),
    ("qq.exe", Chat),
    ("tim.exe", Chat),
    ("wxwork.exe", Chat),
    ("wemeetapp.exe", Chat),
    ("dingtalk.exe", Chat),
    ("feishu.exe", Chat),
    ("lark.exe", Chat),
    ("telegram.exe", Chat),
    ("discord.exe", Chat),
    ("slack.exe", Chat),
    ("whatsapp.exe", Chat),
    ("line.exe", Chat),
    ("zoom.exe", Chat),
    ("ms-teams.exe", Chat),
    ("teams.exe", Chat),
    ("skype.exe", Chat),
    ("signal.exe", Chat),
    ("kakaotalk.exe", Chat),
    ("element.exe", Chat),
    ("yy.exe", Chat),
    ("kook.exe", Chat),
    // 影音
    ("com.spotify.client", Media),
    ("com.apple.music", Media),
    ("com.apple.tv", Media),
    ("com.apple.podcasts", Media),
    ("com.apple.quicktimeplayerx", Media),
    ("com.apple.photos", Media),
    ("org.videolan.vlc", Media),
    ("com.colliderli.iina", Media),
    ("io.mpv", Media),
    ("com.firecore.infuse", Media),
    ("com.netease.163music", Media),
    ("com.tencent.qqmusicmac", Media),
    ("com.tencent.tenvideo", Media),
    ("com.tidal.desktop", Media),
    ("com.amazon.music", Media),
    ("com.obsproject.obs-studio", Media),
    ("spotify.exe", Media),
    ("cloudmusic.exe", Media),
    ("qqmusic.exe", Media),
    ("kugou.exe", Media),
    ("kwmusic.exe", Media),
    ("vlc.exe", Media),
    ("mpv.exe", Media),
    ("potplayermini64.exe", Media),
    ("potplayermini.exe", Media),
    ("mpc-hc64.exe", Media),
    ("mpc-be64.exe", Media),
    ("wmplayer.exe", Media),
    ("applemusic.exe", Media),
    ("itunes.exe", Media),
    ("foobar2000.exe", Media),
    ("aimp.exe", Media),
    ("musicbee.exe", Media),
    ("qqlive.exe", Media),
    ("qyclient.exe", Media),
    ("哔哩哔哩.exe", Media),
    ("tidal.exe", Media),
    ("obs64.exe", Media),
    // 遊戲
    ("com.mojang.minecraftlauncher", Game),
    ("com.gog.galaxy", Game),
    ("com.apple.chess", Game),
    ("net.battle.app", Game),
    ("com.playstation.remoteplay", Game),
    ("com.heroicgameslauncher.hgl", Game),
    ("steam.exe", Game),
    ("steamwebhelper.exe", Game),
    ("epicgameslauncher.exe", Game),
    ("battle.net.exe", Game),
    ("eadesktop.exe", Game),
    ("origin.exe", Game),
    ("upc.exe", Game),
    ("ubisoftconnect.exe", Game),
    ("galaxyclient.exe", Game),
    ("riotclientservices.exe", Game),
    ("riotclientux.exe", Game),
    ("leagueclientux.exe", Game),
    ("league of legends.exe", Game),
    ("wegame.exe", Game),
    ("xboxpcapp.exe", Game),
    ("minecraft.exe", Game),
    ("minecraftlauncher.exe", Game),
    ("genshinimpact.exe", Game),
    ("yuanshen.exe", Game),
    ("starrail.exe", Game),
    ("zenlesszonezero.exe", Game),
    ("dota2.exe", Game),
    ("cs2.exe", Game),
    ("overwatch.exe", Game),
    ("wow.exe", Game),
    ("hearthstone.exe", Game),
    ("eldenring.exe", Game),
    ("gta5.exe", Game),
    ("rdr2.exe", Game),
    ("cyberpunk2077.exe", Game),
    ("bg3.exe", Game),
    ("bg3_dx11.exe", Game),
    ("r5apex.exe", Game),
    ("tslgame.exe", Game),
    ("stardew valley.exe", Game),
    ("terraria.exe", Game),
    ("factorio.exe", Game),
    ("rocketleague.exe", Game),
    ("witcher3.exe", Game),
    ("osu!.exe", Game),
    // 學習
    ("com.apple.ibooksx", Learn),
    ("com.amazon.kindle", Learn),
    ("com.apple.dictionary", Learn),
    ("com.youdao.youdaodict", Learn),
    ("com.eusoft.eudic", Learn),
    ("net.ankiweb.dtop", Learn),
    ("org.zotero.zotero", Learn),
    ("com.wolfram.mathematica", Learn),
    ("com.mathworks.matlab", Learn),
    ("com.goodnotesapp.x", Learn),
    ("com.tencent.weread", Learn),
    ("kindle.exe", Learn),
    ("anki.exe", Learn),
    ("youdaodict.exe", Learn),
    ("eudic.exe", Learn),
    ("zotero.exe", Learn),
    ("mathematica.exe", Learn),
    ("matlab.exe", Learn),
    ("geogebra.exe", Learn),
    ("calibre.exe", Learn),
    // 辦公
    ("com.microsoft.excel", Office),
    ("com.microsoft.powerpoint", Office),
    ("com.microsoft.outlook", Office),
    ("com.microsoft.to-do-mac", Office),
    ("com.apple.iwork.numbers", Office),
    ("com.apple.iwork.keynote", Office),
    ("com.apple.mail", Office),
    ("com.apple.ical", Office),
    ("com.apple.reminders", Office),
    ("com.apple.preview", Office),
    ("com.kingsoft.wpsoffice.mac", Office),
    ("com.adobe.reader", Office),
    ("com.readdle.smartemail-mac", Office),
    ("com.readdle.pdfexpert-mac", Office),
    ("org.mozilla.thunderbird", Office),
    ("com.tencent.foxmail", Office),
    ("com.culturedcode.thingsmac", Office),
    ("com.todoist.mac.todoist", Office),
    ("com.flexibits.fantastical2.mac", Office),
    ("net.xmind.vana.app", Office),
    ("excel.exe", Office),
    ("powerpnt.exe", Office),
    ("outlook.exe", Office),
    ("olk.exe", Office),
    ("mspub.exe", Office),
    ("msaccess.exe", Office),
    ("visio.exe", Office),
    ("winproj.exe", Office),
    ("wps.exe", Office),
    ("et.exe", Office),
    ("wpp.exe", Office),
    ("acrord32.exe", Office),
    ("acrobat.exe", Office),
    ("foxitpdfreader.exe", Office),
    ("sumatrapdf.exe", Office),
    ("thunderbird.exe", Office),
    ("foxmail.exe", Office),
    ("hxoutlook.exe", Office),
    ("xmind.exe", Office),
];

/// An identifier as compared: lowercase, the last path component, and the
/// lowercase path with `\` separators (only when a path was given).
struct Key {
    name: String,
    path: Option<String>,
}

fn key(id: &str) -> Key {
    let lower = id.trim().to_lowercase();
    if lower.contains(['/', '\\']) {
        let path = lower.replace('/', "\\");
        let name = path.rsplit('\\').next().unwrap_or_default().to_owned();
        Key { name, path: Some(path) }
    } else {
        Key { name: lower, path: None }
    }
}

fn user_rule(name: &str, rules: &[Rule<'_>]) -> Option<Target> {
    rules.iter().find(|r| key(r.id).name == name && !name.is_empty()).map(|r| r.target)
}

fn builtin_key(k: &Key) -> Category {
    if k.name.is_empty() {
        return Category::Other;
    }
    if let Some(&(_, c)) = EXACT.iter().find(|(id, _)| *id == k.name) {
        return c;
    }
    let hit = |pat: &&Pattern| match pat.how {
        Match::Prefix => k.name.starts_with(pat.text),
        Match::Suffix => k.name.ends_with(pat.text),
        Match::Folder => k.path.as_deref().is_some_and(|p| p.contains(pat.text)),
    };
    // Highest priority, then the longest text; `max_by_key` keeps the last of
    // equals, so iterate in reverse to keep the earlier rule.
    PATTERNS
        .iter()
        .rev()
        .filter(hit)
        .max_by_key(|pat| (pat.priority, pat.text.len()))
        .map_or(Category::Other, |pat| pat.category)
}

/// The built-in category of an identifier (no user rules).
pub fn builtin(id: &str) -> Category {
    builtin_key(&key(id))
}

/// Where an identifier's time goes: the user's rules first, then the built-in
/// table; unknown → [`Category::Other`]. An empty identifier is `Other`.
pub fn classify(id: &str, rules: &[Rule<'_>]) -> Target {
    let k = key(id);
    user_rule(&k.name, rules).unwrap_or(Target::Category(builtin_key(&k)))
}

/// Owned user rules (identifiers kept lowercase, in memory only), for the tracker.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Rules {
    entries: Vec<(String, Target)>,
}

impl Rules {
    /// Copies the rules; empty identifiers are skipped.
    pub fn new(rules: &[Rule<'_>]) -> Self {
        Self {
            entries: rules
                .iter()
                .map(|r| (key(r.id).name, r.target))
                .filter(|(id, _)| !id.is_empty())
                .collect(),
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Same as [`classify`] with these rules.
    pub fn classify(&self, id: &str) -> Target {
        let k = key(id);
        if k.name.is_empty() {
            return Target::Category(Category::Other);
        }
        self.entries
            .iter()
            .find(|(rule, _)| *rule == k.name)
            .map_or(Target::Category(builtin_key(&k)), |(_, t)| *t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Category::Other;

    #[test]
    fn table_is_lowercase_unique_and_sized() {
        let mut seen = std::collections::BTreeSet::new();
        for (id, _) in EXACT {
            assert_eq!(*id, id.to_lowercase(), "{id}");
            assert_eq!(*id, id.trim());
            assert!(!id.contains(['/', '\\']), "{id}");
            assert!(seen.insert(*id), "duplicate {id}");
        }
        for pat in PATTERNS {
            assert_eq!(pat.text, pat.text.to_lowercase());
            assert!(!pat.text.is_empty());
        }
        let mac = EXACT.iter().filter(|(id, _)| !id.ends_with(".exe")).count();
        let win = EXACT.len() - mac;
        assert!(EXACT.len() >= 250, "{} exact ids", EXACT.len());
        assert!(mac >= 100 && win >= 130, "{mac} macOS, {win} Windows");
        // Every category but Other has entries on both systems.
        for c in Category::ALL.into_iter().filter(|c| *c != Other) {
            assert!(EXACT.iter().any(|(id, k)| *k == c && id.ends_with(".exe")), "{c:?} on Windows");
            assert!(EXACT.iter().any(|(id, k)| *k == c && !id.ends_with(".exe")), "{c:?} on macOS");
        }
    }

    #[test]
    fn exact_ids_and_case() {
        for (id, want) in [
            ("com.microsoft.VSCode", Code),
            ("COM.APPLE.SAFARI", Web),
            ("com.tencent.xinWeChat", Chat),
            ("com.spotify.client", Media),
            ("Code.exe", Code),
            ("CHROME.EXE", Web),
            ("WeChat.exe", Chat),
            ("Weixin.exe", Chat),
            ("QQMusic.exe", Media),
            ("cloudmusic.exe", Media),
            ("steam.exe", Game),
            ("哔哩哔哩.exe", Media),
            ("  winword.exe \n", Write),
        ] {
            assert_eq!(builtin(id), want, "{id}");
            assert_eq!(classify(id, &[]), Target::Category(want), "{id}");
        }
    }

    #[test]
    fn patterns_and_priorities() {
        for (id, want) in [
            ("com.microsoft.VSCodeInsiders", Code),
            ("com.jetbrains.intellij.ce", Code),
            ("com.apple.dt.Instruments", Code),
            ("com.adobe.PremierePro.24", Design),
            ("com.adobe.Photoshop", Design),
            ("com.google.Chrome.canary", Web),
            ("com.apple.SafariTechnologyPreview", Web),
            ("org.mozilla.firefoxdeveloperedition", Web),
            ("unity.Team Cherry.Hollow Knight", Game),
            ("com.valvesoftware.steam", Game),
            ("com.adobe.Acrobat.Pro", Office),
            ("GIMP-2.10.exe", Design),
            // Exact beats a prefix of another category.
            ("com.epicgames.UnrealEngine", Code),
            ("com.epicgames.EpicGamesLauncher", Game),
            // Unreal games.
            ("VALORANT-Win64-Shipping.exe", Game),
            ("FortniteClient-Win64-Shipping.exe", Game),
            // Folders, either separator; the exact table still wins inside them.
            (r"D:\SteamLibrary\steamapps\common\Hades II\Hades2.exe", Game),
            ("C:/Program Files/Epic Games/Some Game/Binaries/game.exe", Game),
            (r"C:\XboxGames\Forza\Content\forza.exe", Game),
            (r"D:\SteamLibrary\steamapps\common\Blender\blender.exe", Design),
            (r"C:\Program Files\Microsoft VS Code\Code.exe", Code),
        ] {
            assert_eq!(builtin(id), want, "{id}");
        }
    }

    #[test]
    fn unknown_and_empty_are_other() {
        for id in ["", "   ", "com.example.nothing", "mystery.exe", "explorer.exe", "com.apple.finder", r"C:\Tools\", "unity"] {
            assert_eq!(builtin(id), Other, "{id:?}");
            assert_eq!(classify(id, &[]), Target::Category(Other), "{id:?}");
        }
    }

    #[test]
    fn user_rules_come_first_in_order() {
        let rules = [
            Rule { id: "com.Spotify.Client", target: Target::Hidden },
            Rule { id: "com.spotify.client", target: Target::Category(Learn) },
            Rule { id: "MyTool.exe", target: Target::Category(Code) },
            Rule { id: "chrome.exe", target: Target::Category(Learn) },
            Rule { id: "", target: Target::Hidden },
        ];
        assert_eq!(classify("com.spotify.client", &rules), Target::Hidden);
        assert_eq!(classify("mytool.EXE", &rules), Target::Category(Code));
        assert_eq!(classify(r"C:\Tools\MyTool.exe", &rules), Target::Category(Code));
        assert_eq!(classify("Chrome.exe", &rules), Target::Category(Learn));
        assert_eq!(classify("msedge.exe", &rules), Target::Category(Web));
        assert_eq!(classify("", &rules), Target::Category(Other), "an empty rule never matches");
        let owned = Rules::new(&rules);
        assert_eq!(owned.len(), 4);
        for id in ["com.spotify.client", "mytool.EXE", r"C:\Tools\MyTool.exe", "Chrome.exe", "msedge.exe", "", "x.exe"] {
            assert_eq!(owned.classify(id), classify(id, &rules), "{id}");
        }
        assert!(Rules::default().is_empty());
    }

    /// The lookup is cheap enough to run on every foreground change.
    #[test]
    fn lookup_is_fast() {
        let ids = ["com.microsoft.VSCode", "mystery.exe", "VALORANT-Win64-Shipping.exe", r"D:\steamapps\common\x\y.exe"];
        let start = std::time::Instant::now();
        let mut n = 0;
        for i in 0..20_000 {
            n += builtin(ids[i % ids.len()]) as usize;
        }
        let per = start.elapsed() / 20_000;
        assert!(n > 0);
        assert!(per < std::time::Duration::from_micros(50), "{per:?} per lookup");
    }
}
