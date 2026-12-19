//! Every error the lane can say, its reason, and the CLI's exit for it
//! (§1.4, §3.5). Each code has one exit; a reason is from its code's closed
//! set. `scripts/oracle_control.py` holds the same table, written apart, and
//! `fixtures/control/codes.json` is what both agree on.

names!(
    /// An error's `code` (§1.4).
    Code {
        BadRequest = "bad_request",
        BadParams = "bad_params",
        UnknownMethod = "unknown_method",
        TooLarge = "too_large",
        Ambiguous = "ambiguous",
        Conflict = "conflict",
        NoDesk = "no_desk",
        Unavailable = "unavailable",
        WrongDaemon = "wrong_daemon",
        Duplicate = "duplicate",
        NotAllowed = "not_allowed",
        Stale = "stale",
        Busy = "busy",
        InProgress = "in_progress",
        RateLimited = "rate_limited",
        Overloaded = "overloaded",
        NotFound = "not_found",
        Unsupported = "unsupported",
        Protocol = "protocol",
        Full = "full",
        Internal = "internal",
        Cancelled = "cancelled",
        Timeout = "timeout",
        UnknownOutcome = "unknown_outcome",
    }
);

names!(
    /// An error's reason: its `why`, or `unknown_outcome`'s `detail` (§3.5).
    Why {
        UserOnly = "user_only",
        Off = "off",
        Stopped = "stopped",
        GrantEnded = "grant_ended",
        FocusedPane = "focused_pane",
        IdPredatesGrant = "id_predates_grant",
        NeedsYou = "needs_you",
        UnsentText = "unsent_text",
        Gesture = "gesture",
        Pointer = "pointer",
        Attaching = "attaching",
        Restoring = "restoring",
        NoRoom = "no_room",
        Fold = "fold",
        NotLive = "not_live",
        RevealsNotLive = "reveals_not_live",
        Phase = "phase",
        // Split panes are off in the window's settings (Shady's ruling on
        // desk #218): a setting, so `unsupported`, never `busy`.
        SplitOff = "split_off",
        Deadline = "deadline",
        Disconnected = "disconnected",
        Expired = "expired",
        DeskGone = "desk_gone",
        RelayRestarted = "relay_restarted",
        SeveralDesks = "several_desks",
        Attachments = "attachments",
    }
);

/// The CLI's exit when a call is ok.
pub const EXIT_OK: u8 = 0;
/// The CLI's exit when it can't reach a relay: connect refused, or the
/// handshake failed (§3.5: "connection failures are listed too"). It says
/// `unavailable` then, whose exit this is.
pub const EXIT_NO_LANE: u8 = 3;

impl Code {
    /// §3.5's table: one exit for each code.
    pub fn exit(self) -> u8 {
        use Code::*;
        match self {
            Full | Internal => 1,
            BadRequest | BadParams | UnknownMethod | TooLarge | Ambiguous | Conflict => 2,
            NoDesk | Unavailable | WrongDaemon | Duplicate => 3,
            NotAllowed => 4,
            Stale => 5,
            Busy | InProgress => 6,
            RateLimited | Overloaded => 7,
            NotFound => 8,
            Unsupported | Protocol => 9,
            Timeout | UnknownOutcome => 10,
            Cancelled => 11,
        }
    }

    /// The reasons this code may carry (§3.5), and whether it must carry
    /// one. Every other code carries none.
    pub fn whys(self) -> (&'static [Why], bool) {
        use Why::*;
        match self {
            Code::NotAllowed => (&[UserOnly, Off, Stopped, GrantEnded, FocusedPane, IdPredatesGrant], true),
            Code::Busy => (&[NeedsYou, UnsentText, Gesture, Pointer, Attaching, Restoring, NoRoom, Fold], true),
            Code::Unsupported => (&[NotLive, RevealsNotLive, Phase, SplitOff], true),
            Code::Cancelled => (&[Deadline, Disconnected, Stopped, GrantEnded], true),
            Code::UnknownOutcome => (&[Expired, DeskGone, RelayRestarted, SeveralDesks], true),
            // §4.4: "past either, `full: attachments`". At 9 panes it is
            // `full` alone.
            Code::Full => (&[Attachments], false),
            _ => (&[], false),
        }
    }

    /// The key a reason goes under: `detail` for `unknown_outcome` (§1.4,
    /// §3.5), `why` for every other code. So `detail` stays free, on the
    /// codes with a `why`, for the object a seen id's outcome is told in
    /// (`detail.outcome`, §3.5).
    pub fn reason_key(self) -> &'static str {
        if self == Code::UnknownOutcome { "detail" } else { "why" }
    }
}

/// One refusal: a code and, where its code takes one, a reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Fault {
    code: Code,
    why: Option<Why>,
}

impl Fault {
    /// `None` if the reason isn't in the code's set, or a code that needs
    /// one has none.
    pub fn new(code: Code, why: Option<Why>) -> Option<Self> {
        let (set, needed) = code.whys();
        let ok = match why {
            Some(w) => set.contains(&w),
            None => !needed,
        };
        ok.then_some(Fault { code, why })
    }

    /// A code that takes no reason.
    pub fn plain(code: Code) -> Self {
        Fault::new(code, None).unwrap_or_else(|| panic!("{code} needs a reason"))
    }

    /// A code with its reason.
    pub fn with(code: Code, why: Why) -> Self {
        Fault::new(code, Some(why)).unwrap_or_else(|| panic!("{code} doesn't take {why}"))
    }

    pub fn code(self) -> Code {
        self.code
    }

    pub fn why(self) -> Option<Why> {
        self.why
    }

    pub fn exit(self) -> u8 {
        self.code.exit()
    }
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.why {
            Some(w) => write!(f, "{}: {w}", self.code),
            None => write!(f, "{}", self.code),
        }
    }
}
