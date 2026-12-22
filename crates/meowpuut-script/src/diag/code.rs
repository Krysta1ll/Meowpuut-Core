//! The diagnostic code catalogue of LANGUAGE.md §12.3, complete.
//!
//! A code never changes meaning once published. Codes that the Rust part of
//! milestone L1 never emits (shader emission, share codes, Studio lint, the
//! runtime) are listed all the same, so later milestones add emitters, not
//! variants. The six `MIG` codes of the abandoned 7.0 draft were never
//! published; their numbers stay reserved and are not in this enum (§2.4).

/// How serious a diagnostic is; its code starts with the matching letter.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum Severity {
    /// `E-`: the script is rejected.
    Error,
    /// `W-`: the script is accepted.
    Warning,
    /// `N-`: a lossless spelling normalisation was applied (§13).
    Note,
    /// `R-`: a runtime event; never produced by this crate.
    Runtime,
}

macro_rules! codes {
    (@not_drawn_yet) => { false };
    (@not_drawn_yet NotDrawnYet) => { true };
    ($( $variant:ident = $text:literal, $severity:ident $($class:ident)?, $summary:literal, $title_zh:literal; )*) => {
        /// A stable diagnostic code.
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
        pub enum Code {
            $( #[doc = $summary] $variant, )*
        }

        impl Code {
            /// Every code, in catalogue order.
            pub const ALL: &'static [Code] = &[ $( Code::$variant, )* ];

            /// The code as it is printed: `E-NAM-001`.
            pub const fn as_str(self) -> &'static str {
                match self { $( Code::$variant => $text, )* }
            }

            /// One line of English saying what the code means.
            pub const fn summary(self) -> &'static str {
                match self { $( Code::$variant => $summary, )* }
            }

            /// Short title for Traditional Chinese (Taiwan) import diagnostics.
            pub const fn title_zh(self) -> &'static str {
                match self { $( Code::$variant => $title_zh, )* }
            }

            /// How serious it is: a column of the table, not derived from
            /// the text, so a typo in a code cannot change it (the smoke
            /// test checks the two agree).
            pub const fn severity(self) -> Severity {
                match self { $( Code::$variant => Severity::$severity, )* }
            }

            /// Valid Mew the `MDL1` draw list does not draw yet (the class
            /// column `NotDrawnYet`): the shipping renderer draws it, so the
            /// studio's strict verify reports it as a notice, never a failure
            /// (`site::verify`).
            pub const fn not_drawn_yet(self) -> bool {
                match self { $( Code::$variant => codes!(@not_drawn_yet $($class)?), )* }
            }
        }
    };
}

impl Code {
    /// The code with this printed form, if there is one.
    pub fn from_text(text: &str) -> Option<Code> {
        Code::ALL.iter().copied().find(|c| c.as_str() == text)
    }
}

impl std::fmt::Display for Code {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

codes! {
    EVer001 = "E-VER-001", Error, "unsupported header version", "不支援的版本";
    WVer002 = "W-VER-002", Warning, "header version is 9.0 or later but the content is the old grammar; handled on the legacy path", "以舊版格式匯入";
    EVer003 = "E-VER-003", Error, "the header is the abandoned, never shipped `@meow 7.x` draft", "不支援的草稿版本";
    EHst001 = "E-HST-001", Error, "unknown host", "未知的執行環境";
    ELex001 = "E-LEX-001", Error, "illegal character", "無效的字元";
    ELex002 = "E-LEX-002", Error, "string not terminated or longer than 24 characters", "無效的字串";
    ELex003 = "E-LEX-003", Error, "unknown unit right after a number", "未知的單位";
    ELex004 = "E-LEX-004", Error, "malformed colour literal", "無效的色碼";
    ELim001 = "E-LIM-001", Error, "source is over the size limit", "檔案超過大小上限";
    ELim002 = "E-LIM-002", Error, "too many tokens", "語彙符號過多";
    ELim003 = "E-LIM-003", Error, "nesting or expression too deep", "巢狀層級過深";
    ELim004 = "E-LIM-004", Error, "too many functions, params, sprites, literals, `draw.shade` targets, `sfx.note` voices or the like", "項目數量超過上限";
    ELim005 = "E-LIM-005", Error, "type nested too deep, a value over 1024 slots, or folding out of working memory", "資料超過空間上限";
    ESyn001 = "E-SYN-001", Error, "expected a token", "語法缺少必要內容";
    ESyn002 = "E-SYN-002", Error, "blocks need `{ }`", "區塊需要大括號";
    ESyn003 = "E-SYN-003", Error, "unbalanced braces or parentheses", "括號未成對";
    ESyn004 = "E-SYN-004", Error, "unknown top-level item", "未知的頂層項目";
    ESyn005 = "E-SYN-005", Error, "a record literal in an `if` or `for` header needs parentheses", "條件中的記錄需要括號";
    ESyn006 = "E-SYN-006", Error, "an expression cannot stand alone as a statement", "運算式不能獨立成句";
    ESyn007 = "E-SYN-007", Error, "comparison operators do not chain", "不可串接比較運算";
    WSyn008 = "W-SYN-008", Warning, "the script ends at this line; what follows is ignored", "已略過結尾文字";
    ENam001 = "E-NAM-001", Error, "unknown name", "未知的名稱";
    ENam002 = "E-NAM-002", Error, "unknown field or method", "未知的欄位或方法";
    ENam003 = "E-NAM-003", Error, "redeclaration or shadowing", "名稱重複宣告";
    ENam004 = "E-NAM-004", Error, "a state field needs the `state.` or `save.` prefix", "欄位缺少前綴";
    ENam005 = "E-NAM-005", Error, "a reserved word or namespace name is used as an identifier", "使用了保留名稱";
    ETyp001 = "E-TYP-001", Error, "type mismatch", "型別不符";
    ETyp002 = "E-TYP-002", Error, "wrong number or type of arguments", "引數數量或型別不符";
    ETyp003 = "E-TYP-003", Error, "a condition must be `bool`", "條件必須是布林值";
    ETyp004 = "E-TYP-004", Error, "no implicit conversion", "不支援隱含轉型";
    ETyp005 = "E-TYP-005", Error, "not every path returns, or the return type does not match", "回傳值不完整或型別不符";
    ETyp006 = "E-TYP-006", Error, "enum literal is not in the set", "未知的列舉值";
    ETyp007 = "E-TYP-007", Error, "`str` cannot be concatenated, indexed or made from a number", "不支援的字串運算";
    ETyp008 = "E-TYP-008", Error, "`list` may only appear in `state`", "清單必須放在狀態區塊";
    ETyp009 = "E-TYP-009", Error, "colours cannot be divided", "色彩不可相除";
    ETyp010 = "E-TYP-010", Error, "array literal length does not match the declaration", "陣列長度不符";
    ETyp011 = "E-TYP-011", Error, "unknown field in an options record", "未知的選項欄位";
    EMut001 = "E-MUT-001", Error, "assignment to a `let`", "不可重新指派常數";
    EMut002 = "E-MUT-002", Error, "modifying an immutable copy", "不可修改唯讀副本";
    EMut003 = "E-MUT-003", Error, "write inside `view` or a pure function", "此處不可寫入資料";
    EMut004 = "E-MUT-004", Error, "`push`, `removeAt` or `clear` on the list being iterated", "不可修改走訪中的清單";
    EEff001 = "E-EFF-001", Error, "`view` writes `state` or `save`", "繪製時不可寫入狀態";
    EEff002 = "E-EFF-002", Error, "a function both draws and acts", "函式不可同時繪製與執行動作";
    EEff003 = "E-EFF-003", Error, "`draw.*` called inside `on`", "事件處理器不可繪製";
    EEff004 = "E-EFF-004", Error, "a top-level `let` depends on a name it may not use, or a `params` default is not a literal", "不允許的常數或預設值";
    EEff005 = "E-EFF-005", Error, "`rand.*` used outside `on`", "僅事件處理器可使用亂數";
    EEff006 = "E-EFF-006", Error, "`draw.translate`, `rotate`, `scale`, `alpha`, `clip` or `blend` used outside `draw.push()`", "繪製設定需要堆疊範圍";
    EEff007 = "E-EFF-007", Error, "`draw.push` and `draw.pop` do not pair up", "繪製堆疊操作未成對";
    EEff008 = "E-EFF-008", Error, "`path.*` used outside `draw.path(...) { }`, or another `draw.*` / nested `draw.path` used inside it", "路徑繪製區塊使用不當";
    ERec001 = "E-REC-001", Error, "recursion", "不支援遞迴";
    EAst001 = "E-AST-001", Error, "`asset.image` takes a literal `img:<sha256>` or `builtin:<name>` id", "圖片代號格式不符";
    EAst002 = "E-AST-002", Error, "a program uses more than 4 distinct images", "圖片數量超過上限";
    EAst003 = "E-AST-003", Error, "`asset.image` outside the initialiser of a top-level `let`", "圖片只能在頂層常數取得";
    EAst004 = "E-AST-004", Error, "decoded images exceed the host's `image_bytes`", "圖片記憶體超過上限";
    ESav001 = "E-SAV-001", Error, "`save` over 32 fields or 256 cells, or holding `text`, `image` or `list`", "存檔結構不符";
    ESav002 = "E-SAV-002", Error, "an `MSB1` save failed verification and was reset", "存檔已重置";
    EBnd001 = "E-BND-001", Error, "loop bound is not statically bounded", "迴圈次數無法確定";
    EBnd002 = "E-BND-002", Error, "a single loop runs more than 4096 times", "迴圈次數過多";
    ETir001 = "E-TIR-001", Error, "the program's tier is above the host's", "執行環境不支援";
    ETir002 = "E-TIR-002", Error, "this host has no such event or view name", "不支援的事件或畫面";
    ETir003 = "E-TIR-003", Error, "a reserved construct (`loop`, `match`, `import`) is not available in 8.0", "此版本不支援此語法";
    ETir004 = "E-TIR-004", Error, "a view the host requires is missing", "缺少必要畫面";
    ECap001 = "E-CAP-001", Error, "a capability the host does not grant is used", "此環境未開放此功能";
    WCap002 = "W-CAP-002", Warning, "`needs` lists a capability that is not used", "宣告了未使用的功能";
    ECap003 = "E-CAP-003", Error, "this host has no free text; use a number template or `L.*`", "此環境限制自訂文字";
    ECrt001 = "E-CRT-001", Error, "unknown `cart` key or illegal value", "喵罐欄位或值無效";
    EKit001 = "E-KIT-001", Error, "unknown kit token", "未知的設計變數";
    WKit002 = "W-KIT-002", Warning, "a `deco.*` component writes a colour, radius or stroke literal outside `kit { }`", "元件未套用設計變數";
    ESpr001 = "E-SPR-001", Error, "sprite size or row width is wrong", "點陣圖尺寸不符";
    ESpr002 = "E-SPR-002", Error, "a sprite palette entry must be a `kit.*` colour", "點陣圖需用設計色票";
    ESlt001 = "E-SLT-001", Error, "a slot where no slot is accepted", "此處不能使用插槽";
    ESlt002 = "E-SLT-002", Error, "a slot depends on a runtime value", "插槽依賴執行期資料";
    ESlt003 = "E-SLT-003", Error, "the slot's type does not fit the position", "插槽型別不符";
    ESlt004 = "E-SLT-004", Error, "the slot lacks the unit suffix this position needs", "插槽缺少正確的單位";
    EKdl001 = "E-KDL-001", Error, "a `keyboard.theme` line has a key or value the keyboard does not know", "鍵盤不認得此主題設定";
    WKdl002 = "W-KDL-002", Warning NotDrawnYet, "a `keyboard.theme` setting the keyboard draw list (MDL1) does not draw yet", "鍵盤繪製尚未支援此效果";
    EGen001 = "E-GEN-001", Error, "a generator outside `layers`, `motifs` or `rigs`", "此區塊不支援產生器";
    EGen002 = "E-GEN-002", Error, "expansion exceeds the block's count limit", "產生的項目過多";
    EBud001 = "E-BUD-001", Error, "static fuel bound of a `view`, slot or shader is over budget", "運算量超過上限";
    EBud002 = "E-BUD-002", Error, "the compile's flash check was cancelled or timed out before it judged the theme", "閃爍檢查被中止，主題尚未判定";
    WBud002 = "W-BUD-002", Warning, "static fuel bound of an `on` handler is over budget", "事件運算量超過上限";
    EBud003 = "E-BUD-003", Error, "state slots over budget", "狀態空間超過上限";
    EBud004 = "E-BUD-004", Error, "static draw-op bound over budget, or baked output over the `views/` size limit", "繪製量超過上限";
    EBud005 = "E-BUD-005", Error, "bytecode or constant pool over the limit", "編譯結果超過上限";
    EShd001 = "E-SHD-001", Error, "`use` names a function that does not exist or does not return `vec4` or `color`", "著色函式無效";
    EShd002 = "E-SHD-002", Error, "the function cannot run on the GPU", "函式無法在 GPU 執行";
    EShd003 = "E-SHD-003", Error, "unknown shader input name", "未知的著色器輸入";
    EShd004 = "E-SHD-004", Error, "more than 64 iterations per pixel", "每像素迴圈次數過多";
    EShd005 = "E-SHD-005", Error, "`LEGACY` output exceeds the old limits", "舊版著色器輸出過長";
    EShd006 = "E-SHD-006", Error, "this emission target does not support the input or function", "此目標不支援此著色器";
    EShd007 = "E-SHD-007", Error, "static fuel bound per pixel is over 2000", "每像素運算量過大";
    EShd008 = "E-SHD-008", Error, "the C-style shader body under an 8.x header cannot be parsed", "無法解析舊式著色器";
    EShd009 = "E-SHD-009", Error, "a legacy shader `for` bound is not an integer literal of at most 64", "舊式著色器迴圈次數無效";
    EShd010 = "E-SHD-010", Error, "the shader exceeds the flicker limit when sampled at import", "著色器閃爍超過上限";
    WShd001 = "W-SHD-001", Warning, "the legacy shader body cannot be parsed; pasted through as text", "舊式著色器保留原文";
    WShd002 = "W-SHD-002", Warning, "the CPU fallback dropped to a lower resolution", "備用繪製解析度降低";
    ETnt001 = "E-TNT-001", Error, "a GPU-only input flows into a CPU call path", "CPU 無法讀取此輸入";
    ETnt002 = "E-TNT-002", Error, "a typing-derived value flows into a feel cue or an env pick", "打字訊號不能決定音效或環境";
    EEnv001 = "E-ENV-001", Error, "one field depends on more than one env axis", "同一欄位依賴多個環境軸";
    EFlk001 = "E-FLK-001", Error, "a timeline or ambient flickers more than 3 times a second", "閃爍超過每秒 3 次";
    EFlk002 = "E-FLK-002", Error, "a shader changes with the clock in a way the flash gate cannot bound", "著色器隨時間變化的速度無法證明在限制內";
    EEnv002 = "E-ENV-002", Error, "a text colour fails the contrast rule under an env pick", "環境配色下文字對比不足";
    ESaf001 = "E-SAF-001", Error, "a literal is blocked by the safety gate", "文字未通過內容檢查";
    ESaf002 = "E-SAF-002", Error, "an identifier is on the brand or game name list", "名稱未通過內容檢查";
    ESaf003 = "E-SAF-003", Error, "text of a baked view or poster, joined in reading order, is blocked, or has 7 or more digits in a row", "畫面文字未通過檢查";
    ESaf004 = "E-SAF-004", Error, "a QR finder pattern was detected in a baked view or poster", "畫面包含類似 QR Code 的圖案";
    ESaf005 = "E-SAF-005", Error, "a small dot imitating a system indicator in a compact or minimal presentation", "圖案與系統指示燈相似";
    WSaf006 = "W-SAF-006", Warning, "(Studio) the number next to a `bolt` icon is not computed from `battery.level`", "電量指示未使用電池資料";
    EImp001 = "E-IMP-001", Error, "invalid theme parameter overrides", "匯入參數無效";
    EImp002 = "E-IMP-002", Error, "theme rejected by the legacy parser or product validator", "主題格式無效";
    WImp001 = "W-IMP-001", Warning, "multiple script candidates were found", "找到多份腳本";
    WImp002 = "W-IMP-002", Warning, "the legacy theme normalizer adjusted supplied values", "已調整舊版主題值";
    WImp003 = "W-IMP-003", Warning, "the product validator reported a theme warning", "主題驗證提醒";
    WImp004 = "W-IMP-004", Warning, "the converted theme.json does not carry blocks that only the source holds", "聲音、觸感等設定保留在原始碼裡";
    WCon001 = "W-CON-001", Warning, "some samples in the parameter range fail the contrast rules", "部分參數設定對比不足";
    EOut001 = "E-OUT-001", Error, "unknown base garment id, or a `gar:` garment that is not baked on this device", "未知的基底服裝";
    EOut002 = "E-OUT-002", Error, "the garment's slot differs from the `wear`, or it does not fit a cat `for` names", "服裝與部位或貓咪不符";
    EOut003 = "E-OUT-003", Error, "unknown shape parameter, or a value outside 0..1", "版型參數無效";
    EOut004 = "E-OUT-004", Error, "two garments in one slot, or a stack the garment table does not list as compatible", "服裝層疊不相容";
    EOut005 = "E-OUT-005", Error, "a region without a fabric, an unknown region or an unknown fabric", "區域布料設定有誤";
    EOut006 = "E-OUT-006", Error, "`sway`, `shade`, `depth` or a `print` transform out of range", "衣裝數值超出範圍";
    EOut007 = "E-OUT-007", Error, "a fabric's per-pixel fuel bound is over 1200 or it iterates more than 32 times", "布料運算量過高";
    EOut008 = "E-OUT-008", Error, "more than four fabrics", "布料數量過多";
    EOut009 = "E-OUT-009", Error, "the `outfit` block or one of its fields is missing, or the `wear` count is not 1..6", "衣裝設定不完整";
    EOut010 = "E-OUT-010", Error, "a baked garment is over the per-item budget", "服裝超過預算";
    EOut011 = "E-OUT-011", Error, "more than one `print`, or a region that takes no print", "印花設定有誤";
    EPat001 = "E-PAT-001", Error, "a panel is not closed, does not start with `path.move`, or has an edge without segments or an undeclared edge", "版片輪廓有誤";
    EPat002 = "E-PAT-002", Error, "a panel outline crosses itself", "版片輪廓自交";
    EPat003 = "E-PAT-003", Error, "`seam` or `pin` names an unknown panel, edge or bone, or a bone the slot does not allow", "縫線或固定點有誤";
    EPat004 = "E-PAT-004", Error, "the two edges of a seam differ in length by more than 2 %", "縫線兩邊長度不符";
    EPat005 = "E-PAT-005", Error, "an edge belongs to more than one seam", "邊重複縫合";
    EPat006 = "E-PAT-006", Error, "too many panels, seams, pins, verbs or points, or a panel too large", "版型超過上限";
    EPat007 = "E-PAT-007", Error, "unknown `body.*` name", "未知的量身數值";
    EPat008 = "E-PAT-008", Error, "unknown placement, region or cloth, or a panel without `region`, `cloth` or `place`", "版片設定有誤";
    EPat009 = "E-PAT-009", Error, "a `cloth` value out of range, or a preset the slot does not allow", "布料參數無效";
    EPat010 = "E-PAT-010", Error, "the sewn panels are not connected or a seam makes a non-manifold edge", "縫合結構無效";
    EBake001 = "E-BAKE-001", Error, "(baker) a seam is still open after draping", "縫線未合攏";
    EBake002 = "E-BAKE-002", Error, "(baker) the draped garment leaves its slot's shell band", "服裝離毛皮距離超出範圍";
    EBake003 = "E-BAKE-003", Error, "(baker) the cloth stretches more than 1.15", "布料拉伸過度";
    EBake004 = "E-BAKE-004", Error, "(baker) a clip check failed after skinning", "動作檢查未通過";
    EBake005 = "E-BAKE-005", Error, "(baker) over budget at every mesh resolution", "烘焙結果超過預算";
    EPkg001 = "E-PKG-001", Error, "share code damaged or checksum mismatch", "分享碼已損毀";
    EPkg002 = "E-PKG-002", Error, "share code over the length limit", "分享碼過長";
    EStu001 = "E-STU-001", Error, "(Studio) the component holds a section or header that belongs to another component", "元件含有不屬於它的區段";
    EStu002 = "E-STU-002", Error, "(Studio) the revision is the same program as the current head", "修改後與目前版本相同";
    NNrm001 = "N-NRM-001", Note, "took the block with the `@meow` line out of a fence or surrounding chat", "已擷取貼上的腳本";
    NNrm002 = "N-NRM-002", Note, "header version written in full", "已補全版本號";
    NNrm003 = "N-NRM-003", Note, "host alias replaced by the full host id", "已展開環境別名";
    NNrm004 = "N-NRM-004", Note, "top-level `const` or `var` became `let`", "已轉成常數宣告";
    NNrm005 = "N-NRM-005", Note, "`function` or `def` became `fn`", "已統一函式宣告";
    NNrm006 = "N-NRM-006", Note, "`===`, `!==`, `and`, `or`, `not` became `==`, `!=`, `&&`, `||`, `!`", "已統一布林運算符號";
    NNrm007 = "N-NRM-007", Note, "`float2/3/4(...)` became `vec2/3/4(...)`", "已統一向量寫法";
    NNrm008 = "N-NRM-008", Note, "`Math.` prefix removed, `Math.PI` became `3.14159`", "已統一數學寫法";
    NNrm009 = "N-NRM-009", Note, "`i++`, `i--`, `++i` became `i += 1`, `i -= 1`", "已統一遞增或遞減寫法";
    NNrm010 = "N-NRM-010", Note, "C-style `for` became a range `for`", "已轉成範圍迴圈";
    NNrm011 = "N-NRM-011", Note, "`40%` not followed by an operand became `0.4`", "已換算百分比";
    NNrm012 = "N-NRM-012", Note, "two statements on one line were split", "已拆分同列敘述";
    NNrm013 = "N-NRM-013", Note, "`elif` or `elseif` became `else if`", "已統一條件分支寫法";
    NNrm014 = "N-NRM-014", Note, "`if` in expression position became `? :`", "已統一條件運算式";
    NNrm015 = "N-NRM-015", Note, "trailing comma or extra `;` removed", "已移除多餘的標點";
    NNrm016 = "N-NRM-016", Note, "type annotation `float`, `int`, `number`, `boolean` or `string` renamed", "已統一型別名稱";
    NNrm017 = "N-NRM-017", Note, "`enum(\"a\", \"b\")` as a type became `\"a\" | \"b\"`", "已統一列舉寫法";
    NNrm018 = "N-NRM-018", Note, "`on tick()` became `on tick`", "已移除事件括號";
    NNrm019 = "N-NRM-019", Note, "top-level `needs` moved into `cart { }`", "已移動功能宣告";
    NNrm020 = "N-NRM-020", Note, "`needs` was missing a capability; added", "已補上功能宣告";
    NNrm021 = "N-NRM-021", Note, "slot unit written inside the braces; not repaired (reported as E-SLT-004)", "插槽單位應寫在括號外";
    NNrm022 = "N-NRM-022", Note, "`needs: haptics` became `haptic`", "已統一震動功能名稱";
    NNrm023 = "N-NRM-023", Note, "curly quotes around a string became `\"`", "已統一引號";
    NNrm024 = "N-NRM-024", Note, "a `params` default off its step grid or outside its range was moved onto it (LANGUAGE.md §13)", "已調整參數預設值";
    WA11y001 = "W-A11Y-001", Warning, "(Studio) the `view` never calls `a11y`", "畫面缺少輔助說明";
    WA11y002 = "W-A11Y-002", Warning, "(Studio) a second `a11y` in one `view` run was ignored", "已略過重複的輔助說明";
    WRun001 = "W-RUN-001", Warning, "(Studio) division by zero", "發生除以零";
    WRun002 = "W-RUN-002", Warning, "(Studio) index out of bounds was clamped or ignored", "索引超出範圍";
    WRun003 = "W-RUN-003", Warning, "(Studio) the result of `push` was dropped and the list had been full", "清單已滿";
    RFuel = "R-FUEL", Runtime, "a handler ran out of fuel and was rolled back", "事件用完運算額度";
    RDraw = "R-DRAW", Runtime, "the draw list is full; further ops were dropped", "畫面超過繪製額度";
    RArea = "R-AREA", Runtime, "the area budget is used up; further ops were dropped", "畫面超過面積額度";
    RDrw001 = "R-DRW-001", Runtime, "first verb of `draw.path` was not `path.move`; this path op was dropped", "路徑未以移動指令開頭";
}
