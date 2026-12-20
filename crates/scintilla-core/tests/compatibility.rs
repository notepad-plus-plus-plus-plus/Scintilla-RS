//! Compatibility locks: every implemented message number must match the
//! upstream Scintilla `Message` enum exactly as shipped in Notepad++'s
//! `include/ScintillaMessages.h`. These values are a public contract; a
//! failing assert here is a regression, never "a new number to update".

use scintilla_core::{CP_UTF8, Editor, Message, find_option};

/// Upstream message numbers, transcribed from `ScintillaMessages.h`
/// (`enum class Message`) of the Scintilla bundled with Notepad++.
const UPSTREAM: &[(&str, u32)] = &[
    ("SCI_ADDTEXT", 2001),
    ("SCI_INSERTTEXT", 2003),
    ("SCI_CLEARALL", 2004),
    ("SCI_CLEARDOCUMENTSTYLE", 2005),
    ("SCI_GETLENGTH", 2006),
    ("SCI_GETCHARAT", 2007),
    ("SCI_GETCURRENTPOS", 2008),
    ("SCI_GETANCHOR", 2009),
    ("SCI_GETSTYLEAT", 2010),
    ("SCI_REDO", 2011),
    ("SCI_SETUNDOCOLLECTION", 2012),
    ("SCI_SELECTALL", 2013),
    ("SCI_SETSAVEPOINT", 2014),
    ("SCI_CANREDO", 2016),
    ("SCI_GOTOLINE", 2024),
    ("SCI_GOTOPOS", 2025),
    ("SCI_SETANCHOR", 2026),
    ("SCI_GETCURLINE", 2027),
    ("SCI_GETENDSTYLED", 2028),
    ("SCI_CONVERTEOLS", 2029),
    ("SCI_GETEOLMODE", 2030),
    ("SCI_SETEOLMODE", 2031),
    ("SCI_STARTSTYLING", 2032),
    ("SCI_SETSTYLING", 2033),
    ("SCI_SETTABWIDTH", 2036),
    ("SCI_SETCODEPAGE", 2037),
    ("SCI_SETWORDCHARS", 2077),
    ("SCI_BEGINUNDOACTION", 2078),
    ("SCI_ENDUNDOACTION", 2079),
    ("SCI_GETLINEENDPOSITION", 2136),
    ("SCI_GETCODEPAGE", 2137),
    ("SCI_GETREADONLY", 2140),
    ("SCI_SETCURRENTPOS", 2141),
    ("SCI_SETSELECTIONSTART", 2142),
    ("SCI_GETSELECTIONSTART", 2143),
    ("SCI_SETSELECTIONEND", 2144),
    ("SCI_GETSELECTIONEND", 2145),
    ("SCI_POSITIONFROMLINE", 2167),
    ("SCI_LINEFROMPOSITION", 2166),
    ("SCI_SETSEL", 2160),
    ("SCI_GETSELTEXT", 2161),
    ("SCI_GETMODIFY", 2159),
    ("SCI_GETLINE", 2153),
    ("SCI_GETLINECOUNT", 2154),
    ("SCI_SETTEXT", 2181),
    ("SCI_GETTEXT", 2182),
    ("SCI_GETTEXTLENGTH", 2183),
    ("SCI_SETTARGETSTART", 2190),
    ("SCI_GETTARGETSTART", 2191),
    ("SCI_SETTARGETEND", 2192),
    ("SCI_GETTARGETEND", 2193),
    ("SCI_REPLACETARGET", 2194),
    ("SCI_REPLACETARGETRE", 2195),
    ("SCI_SEARCHINTARGET", 2197),
    ("SCI_SETSEARCHFLAGS", 2198),
    ("SCI_GETSEARCHFLAGS", 2199),
    ("SCI_APPENDTEXT", 2282),
    ("SCI_LINELENGTH", 2350),
    ("SCI_SEARCHNEXT", 2367),
    ("SCI_SEARCHPREV", 2368),
    ("SCI_SETINDENT", 2122),
    ("SCI_GETINDENT", 2123),
    ("SCI_SETUSETABS", 2124),
    ("SCI_GETUSETABS", 2125),
    ("SCI_SETLINEINDENTATION", 2126),
    ("SCI_GETLINEINDENTATION", 2127),
    ("SCI_GETLINEINDENTPOSITION", 2128),
    ("SCI_GETCOLUMN", 2129),
    ("SCI_SETTABINDENTS", 2260),
    ("SCI_GETTABINDENTS", 2261),
    ("SCI_SETBACKSPACEUNINDENTS", 2262),
    ("SCI_GETBACKSPACEUNINDENTS", 2263),
    ("SCI_WORDSTARTPOSITION", 2266),
    ("SCI_WORDENDPOSITION", 2267),
    ("SCI_TAB", 2327),
    ("SCI_BACKTAB", 2328),
    ("SCI_NEWLINE", 2329),
    ("SCI_LINEINDENT", 2813),
    ("SCI_LINEDEDENT", 2814),
    ("SCI_GETEDGECOLUMN", 2360),
    ("SCI_SETEDGECOLUMN", 2361),
    ("SCI_GETEDGEMODE", 2362),
    ("SCI_SETEDGEMODE", 2363),
    ("SCI_GETEDGECOLOUR", 2364),
    ("SCI_SETEDGECOLOUR", 2365),
    ("SCI_GETMULTIEDGECOLUMN", 2749),
    ("SCI_FINDCOLUMN", 2456),
    ("SCI_CANPASTE", 2173),
    ("SCI_CUT", 2177),
    ("SCI_COPY", 2178),
    ("SCI_PASTE", 2179),
    ("SCI_CLEAR", 2180),
    ("SCI_COPYRANGE", 2419),
    ("SCI_COPYTEXT", 2420),
    ("SCI_COPYALLOWLINE", 2519),
    ("SCI_CUTALLOWLINE", 2810),
    ("SCI_SETCOPYSEPARATOR", 2811),
    ("SCI_GETCOPYSEPARATOR", 2812),
    ("SCI_SETPASTECONVERTENDINGS", 2467),
    ("SCI_GETPASTECONVERTENDINGS", 2468),
    ("SCI_FINDTEXT", 2150),
    ("SCI_FINDTEXTFULL", 2196),
    ("SCI_GETTEXTRANGE", 2162),
    ("SCI_GETTEXTRANGEFULL", 2039),
    ("SCI_POSITIONBEFORE", 2417),
    ("SCI_POSITIONAFTER", 2418),
    ("SCI_SETREADONLY", 2171),
    ("SCI_REPLACESEL", 2170),
    ("SCI_CANUNDO", 2174),
    ("SCI_EMPTYUNDOBUFFER", 2175),
    ("SCI_UNDO", 2176),
    ("SCI_GETTABWIDTH", 2121),
    ("SCI_GETWORDCHARS", 2646),
    ("SCI_MARKERLINEFROMHANDLE", 2017),
    ("SCI_MARKERDELETEHANDLE", 2018),
    ("SCI_MARKERADD", 2043),
    ("SCI_MARKERDELETE", 2044),
    ("SCI_MARKERDELETEALL", 2045),
    ("SCI_MARKERGET", 2046),
    ("SCI_MARKERNEXT", 2047),
    ("SCI_MARKERPREVIOUS", 2048),
    ("SCI_MARKERADDSET", 2466),
    ("SCI_MARKERHANDLEFROMLINE", 2732),
    ("SCI_MARKERNUMBERFROMLINE", 2733),
    ("SCI_SETFOLDLEVEL", 2222),
    ("SCI_GETFOLDLEVEL", 2223),
    ("SCI_GETLASTCHILD", 2224),
    ("SCI_GETFOLDPARENT", 2225),
    ("SCI_GETLINEVISIBLE", 2228),
    ("SCI_SETFOLDEXPANDED", 2229),
    ("SCI_GETFOLDEXPANDED", 2230),
    ("SCI_SETLINESTATE", 2092),
    ("SCI_GETLINESTATE", 2093),
    ("SCI_GETMAXLINESTATE", 2094),
    ("SCI_WORDLEFT", 2308),
    ("SCI_WORDRIGHT", 2310),
    ("SCI_WORDLEFTEND", 2439),
    ("SCI_WORDRIGHTEND", 2441),
    ("SCI_WORDPARTLEFT", 2390),
    ("SCI_WORDPARTRIGHT", 2392),
    ("SCI_HOME", 2312),
    ("SCI_LINEEND", 2314),
    ("SCI_VCHOME", 2331),
    ("SCI_DOCUMENTSTART", 2316),
    ("SCI_DOCUMENTEND", 2318),
    ("SCI_LINESJOIN", 2288),
    ("SCI_DELWORDLEFT", 2335),
    ("SCI_DELWORDRIGHT", 2336),
    ("SCI_DELLINELEFT", 2395),
    ("SCI_DELLINERIGHT", 2396),
    ("SCI_LINEDELETE", 2338),
    ("SCI_LINETRANSPOSE", 2339),
    ("SCI_LINEDUPLICATE", 2404),
    ("SCI_TARGETWHOLEDOCUMENT", 2690),
    ("SCI_TARGETFROMSELECTION", 2287),
    ("SCI_INDICSETSTYLE", 2080),
    ("SCI_INDICGETSTYLE", 2081),
    ("SCI_INDICSETFORE", 2082),
    ("SCI_INDICGETFORE", 2083),
    ("SCI_INDICSETUNDER", 2510),
    ("SCI_INDICGETUNDER", 2511),
    ("SCI_SETINDICATORCURRENT", 2500),
    ("SCI_GETINDICATORCURRENT", 2501),
    ("SCI_SETINDICATORVALUE", 2502),
    ("SCI_GETINDICATORVALUE", 2503),
    ("SCI_INDICATORFILLRANGE", 2504),
    ("SCI_INDICATORCLEARRANGE", 2505),
    ("SCI_INDICATORALLONFOR", 2506),
    ("SCI_INDICATORVALUEAT", 2507),
    ("SCI_INDICATORSTART", 2508),
    ("SCI_INDICATOREND", 2509),
    ("SCI_GETTAG", 2616),
    ("SCI_POSITIONRELATIVE", 2670),
    ("SCI_ANNOTATIONSETTEXT", 2540),
    ("SCI_ANNOTATIONGETTEXT", 2541),
    ("SCI_ANNOTATIONSETSTYLE", 2542),
    ("SCI_ANNOTATIONGETSTYLE", 2543),
    ("SCI_ANNOTATIONSETSTYLES", 2544),
    ("SCI_ANNOTATIONGETSTYLES", 2545),
    ("SCI_ANNOTATIONGETLINES", 2546),
    ("SCI_ANNOTATIONCLEARALL", 2547),
    ("SCI_ANNOTATIONSETVISIBLE", 2548),
    ("SCI_ANNOTATIONGETVISIBLE", 2549),
    ("SCI_GETSELECTIONS", 2570),
    ("SCI_CLEARSELECTIONS", 2571),
    ("SCI_ADDSELECTION", 2573),
    ("SCI_SETMAINSELECTION", 2574),
    ("SCI_GETMAINSELECTION", 2575),
    ("SCI_SETSELECTIONNCARET", 2576),
    ("SCI_GETSELECTIONNCARET", 2577),
    ("SCI_SETSELECTIONNANCHOR", 2578),
    ("SCI_GETSELECTIONNANCHOR", 2579),
    ("SCI_SETSELECTIONNCARETVIRTUALSPACE", 2580),
    ("SCI_GETSELECTIONNCARETVIRTUALSPACE", 2581),
    ("SCI_SETSELECTIONNANCHORVIRTUALSPACE", 2582),
    ("SCI_GETSELECTIONNANCHORVIRTUALSPACE", 2583),
    ("SCI_SETSELECTIONNSTART", 2584),
    ("SCI_GETSELECTIONNSTART", 2585),
    ("SCI_SETSELECTIONNEND", 2586),
    ("SCI_GETSELECTIONNEND", 2587),
    ("SCI_GETSELECTIONEMPTY", 2650),
    ("SCI_ROTATESELECTION", 2606),
    ("SCI_SWAPMAINANCHORCARET", 2607),
    ("SCI_SETMULTIPLESELECTION", 2563),
    ("SCI_GETMULTIPLESELECTION", 2564),
    ("SCI_SETADDITIONALSELECTIONTYPING", 2565),
    ("SCI_GETADDITIONALSELECTIONTYPING", 2566),
    ("SCI_SETMULTIPASTE", 2614),
    ("SCI_GETMULTIPASTE", 2615),
    ("SCI_SETVIRTUALSPACEOPTIONS", 2596),
    ("SCI_GETVIRTUALSPACEOPTIONS", 2597),
    ("SCI_SETRECTANGULARSELECTIONMODIFIER", 2598),
    ("SCI_GETRECTANGULARSELECTIONMODIFIER", 2599),
    ("SCI_LOWERCASE", 2340),
    ("SCI_UPPERCASE", 2341),
    ("SCI_SELECTIONDUPLICATE", 2469),
    ("SCI_MOVESELECTEDLINESUP", 2620),
    ("SCI_MOVESELECTEDLINESDOWN", 2621),
    ("SCI_TARGETASUTF8", 2447),
    ("SCI_ENCODEDFROMUTF8", 2449),
    ("SCI_COUNTCODEUNITS", 2715),
    ("SCI_POSITIONRELATIVECODEUNITS", 2716),
    ("SCI_SETCHANGEHISTORY", 2780),
    ("SCI_GETCHANGEHISTORY", 2781),
    ("SCI_SETOVERTYPE", 2186),
    ("SCI_GETOVERTYPE", 2187),
    ("SCI_MULTIPLESELECTADDNEXT", 2688),
    ("SCI_MULTIPLESELECTADDEACH", 2689),
    ("SCI_COUNTCHARACTERS", 2633),
    ("SCI_LINEDOWN", 2300),
    ("SCI_LINEDOWNEXTEND", 2301),
    ("SCI_LINEUP", 2302),
    ("SCI_LINEUPEXTEND", 2303),
    ("SCI_CHARLEFT", 2304),
    ("SCI_CHARLEFTEXTEND", 2305),
    ("SCI_CHARRIGHT", 2306),
    ("SCI_CHARRIGHTEXTEND", 2307),
    ("SCI_WORDLEFTEXTEND", 2309),
    ("SCI_WORDRIGHTEXTEND", 2311),
    ("SCI_HOMEEXTEND", 2313),
    ("SCI_LINEENDEXTEND", 2315),
    ("SCI_DOCUMENTSTARTEXTEND", 2317),
    ("SCI_DOCUMENTENDEXTEND", 2319),
    ("SCI_WORDLEFTENDEXTEND", 2440),
    ("SCI_WORDRIGHTENDEXTEND", 2442),
    ("SCI_WORDPARTLEFTEXTEND", 2391),
    ("SCI_WORDPARTRIGHTEXTEND", 2393),
    ("SCI_VCHOMEEXTEND", 2332),
    ("SCI_DELWORDRIGHTEND", 2518),
    ("SCI_SETSELECTIONMODE", 2422),
    ("SCI_GETSELECTIONMODE", 2423),
    ("SCI_LINEDOWNRECTEXTEND", 2426),
    ("SCI_LINEUPRECTEXTEND", 2427),
    ("SCI_CHARLEFTRECTEXTEND", 2428),
    ("SCI_CHARRIGHTRECTEXTEND", 2429),
    ("SCI_HOMERECTEXTEND", 2430),
    ("SCI_LINEENDRECTEXTEND", 2432),
    ("SCI_SETRECTANGULARSELECTIONCARET", 2588),
    ("SCI_GETRECTANGULARSELECTIONCARET", 2589),
    ("SCI_SETRECTANGULARSELECTIONANCHOR", 2590),
    ("SCI_GETRECTANGULARSELECTIONANCHOR", 2591),
    ("SCI_GETUNDOCOLLECTION", 2019),
    ("SCI_HIDESELECTION", 2163),
    ("SCI_GETSELECTIONHIDDEN", 2088),
    ("SCI_SETEVENTMASK", 2373),
    ("SCI_LINEREVERSE", 2354),
    ("SCI_PARADOWN", 2413),
    ("SCI_PARADOWNEXTEND", 2414),
    ("SCI_PARAUP", 2415),
    ("SCI_PARAUPEXTEND", 2416),
    ("SCI_DELETERANGE", 2645),
    ("SCI_CHANGEINSERTION", 2672),
    ("SCI_AUTOCSHOW", 2100),
    ("SCI_AUTOCCANCEL", 2101),
    ("SCI_AUTOCACTIVE", 2102),
    ("SCI_AUTOCPOSSTART", 2103),
    ("SCI_AUTOCCOMPLETE", 2104),
    ("SCI_AUTOCSTOPS", 2105),
    ("SCI_AUTOCSETSEPARATOR", 2106),
    ("SCI_AUTOCGETSEPARATOR", 2107),
    ("SCI_AUTOCSELECT", 2108),
    ("SCI_AUTOCSETCANCELATSTART", 2110),
    ("SCI_AUTOCGETCANCELATSTART", 2111),
    ("SCI_AUTOCSETFILLUPS", 2112),
    ("SCI_AUTOCSETCHOOSESINGLE", 2113),
    ("SCI_AUTOCGETCHOOSESINGLE", 2114),
    ("SCI_AUTOCSETIGNORECASE", 2115),
    ("SCI_AUTOCGETIGNORECASE", 2116),
    ("SCI_USERLISTSHOW", 2117),
    ("SCI_AUTOCSETAUTOHIDE", 2118),
    ("SCI_AUTOCGETAUTOHIDE", 2119),
    ("SCI_AUTOCGETCURRENT", 2445),
    ("SCI_AUTOCGETCURRENTTEXT", 2610),
    ("SCI_AUTOCSETORDER", 2660),
    ("SCI_AUTOCGETORDER", 2661),
    ("SCI_SETRECTANGULARSELECTIONCARETVIRTUALSPACE", 2592),
    ("SCI_GETRECTANGULARSELECTIONCARETVIRTUALSPACE", 2593),
    ("SCI_SETRECTANGULARSELECTIONANCHORVIRTUALSPACE", 2594),
    ("SCI_GETRECTANGULARSELECTIONANCHORVIRTUALSPACE", 2595),
    ("SCI_GETSELECTIONNSTARTVIRTUALSPACE", 2726),
    ("SCI_GETSELECTIONNENDVIRTUALSPACE", 2727),
    ("SCI_SETTARGETSTARTVIRTUALSPACE", 2728),
    ("SCI_GETTARGETSTARTVIRTUALSPACE", 2729),
    ("SCI_SETTARGETENDVIRTUALSPACE", 2730),
    ("SCI_GETTARGETENDVIRTUALSPACE", 2731),
    ("SCI_TOGGLEFOLD", 2231),
    ("SCI_ENSUREVISIBLE", 2232),
    ("SCI_SETFOLDFLAGS", 2233),
    ("SCI_ENSUREVISIBLEENFORCEPOLICY", 2234),
    ("SCI_GETALLLINESVISIBLE", 2236),
    ("SCI_FOLDLINE", 2237),
    ("SCI_FOLDCHILDREN", 2238),
    ("SCI_EXPANDCHILDREN", 2239),
    ("SCI_FOLDALL", 2662),
    ("SCI_SETAUTOMATICFOLD", 2663),
    ("SCI_GETAUTOMATICFOLD", 2664),
    ("SCI_CONTRACTEDFOLDNEXT", 2618),
    ("SCI_TOGGLEFOLDSHOWTEXT", 2700),
    ("SCI_FOLDDISPLAYTEXTSETSTYLE", 2701),
    ("SCI_FOLDDISPLAYTEXTGETSTYLE", 2707),
    ("SCI_SETDEFAULTFOLDDISPLAYTEXT", 2722),
    ("SCI_GETDEFAULTFOLDDISPLAYTEXT", 2723),
    ("SCI_INDICSETHOVERSTYLE", 2680),
    ("SCI_INDICGETHOVERSTYLE", 2681),
    ("SCI_INDICSETHOVERFORE", 2682),
    ("SCI_INDICGETHOVERFORE", 2683),
    ("SCI_INDICSETFLAGS", 2684),
    ("SCI_INDICGETFLAGS", 2685),
    ("SCI_ISRANGEWORD", 2691),
    ("SCI_SETIDLESTYLING", 2692),
    ("SCI_GETIDLESTYLING", 2693),
    ("SCI_MULTIEDGEADDLINE", 2694),
    ("SCI_MULTIEDGECLEARALL", 2695),
    ("SCI_SETMOUSEWHEELCAPTURES", 2696),
    ("SCI_GETMOUSEWHEELCAPTURES", 2697),
    ("SCI_GETTABDRAWMODE", 2698),
    ("SCI_SETTABDRAWMODE", 2699),
];

#[test]
fn every_implemented_message_matches_upstream_number() {
    for (name, number) in UPSTREAM {
        let message = Message::from_code(*number)
            .unwrap_or_else(|| panic!("{name} ({number}) is not implemented"));
        assert_eq!(
            message.code(),
            *number,
            "{name}: discriminant diverged from upstream"
        );
        assert_eq!(message.name(), *name, "name mismatch for {number}");
    }
}

#[test]
fn implemented_set_covers_exactly_the_locked_table() {
    assert_eq!(
        Message::ALL.len(),
        UPSTREAM.len(),
        "Message::ALL and the compatibility table disagree in size; \
         every new message must be added to tests/compatibility.rs"
    );
    for message in Message::ALL {
        assert!(
            UPSTREAM.iter().any(|(_, n)| *n == message.code()),
            "message {} ({}) is not in the upstream table",
            message.name(),
            message.code()
        );
    }
}

#[test]
fn no_duplicate_message_numbers() {
    let mut codes: Vec<u32> = Message::ALL.iter().map(|m| m.code()).collect();
    codes.sort_unstable();
    let count = codes.len();
    codes.dedup();
    assert_eq!(
        codes.len(),
        count,
        "duplicate message number in Message::ALL"
    );
}

#[test]
fn dispatch_routes_by_raw_upstream_number() {
    let mut editor = Editor::new();
    let mut out = [0u8; 64];
    // SCI_ADDTEXT = 2001
    let mut io = scintilla_core::MessageIO::new(b"hello", &mut []);
    assert_eq!(editor.dispatch(2001, 5, 0, &mut io), 5);
    // SCI_GETTEXT = 2182
    let mut io = scintilla_core::MessageIO::new(&[], &mut out);
    assert_eq!(editor.dispatch(2182, 64, 0, &mut io), 5);
    assert_eq!(&out[..6], b"hello\0");
    // Unknown number returns 0.
    let mut io = scintilla_core::MessageIO::new(&[], &mut []);
    assert_eq!(editor.dispatch(9999, 0, 0, &mut io), 0);
}

#[test]
fn auxiliary_constants_match_upstream() {
    // ScintillaTypes.h FindOption.
    assert_eq!(find_option::NONE, 0x0);
    assert_eq!(find_option::WHOLE_WORD, 0x2);
    assert_eq!(find_option::MATCH_CASE, 0x4);
    assert_eq!(find_option::WORD_START, 0x0010_0000);
    assert_eq!(find_option::REG_EXP, 0x0020_0000);
    assert_eq!(find_option::POSIX, 0x0040_0000);
    assert_eq!(find_option::CXX11_REGEX, 0x0080_0000);
    // Scintilla.h SC_CP_UTF8.
    assert_eq!(CP_UTF8, 65001);
    // ScintillaTypes.h ModificationFlags.
    use scintilla_core::modification_flags as mf;
    assert_eq!(mf::INSERT_TEXT, 0x1);
    assert_eq!(mf::DELETE_TEXT, 0x2);
    assert_eq!(mf::CHANGE_STYLE, 0x4);
    assert_eq!(mf::CHANGE_FOLD, 0x8);
    assert_eq!(mf::USER, 0x10);
    assert_eq!(mf::UNDO, 0x20);
    assert_eq!(mf::REDO, 0x40);
    assert_eq!(mf::MULTI_STEP_UNDO_REDO, 0x80);
    assert_eq!(mf::LAST_STEP_IN_UNDO_REDO, 0x100);
    assert_eq!(mf::CHANGE_MARKER, 0x200);
    assert_eq!(mf::BEFORE_INSERT, 0x400);
    assert_eq!(mf::BEFORE_DELETE, 0x800);
    assert_eq!(mf::MULTILINE_UNDO_REDO, 0x1000);
    assert_eq!(mf::START_ACTION, 0x2000);
    assert_eq!(mf::CHANGE_LINE_STATE, 0x8000);
    // SC_EOL_CRLF / SC_EOL_CR / SC_EOL_LF via EolMode discriminants.
    assert_eq!(scintilla_core::EolMode::default() as u32, 0);
    assert_eq!(scintilla_core::EolMode::Cr as u32, 1);
    assert_eq!(scintilla_core::EolMode::Lf as u32, 2);
}

#[test]
fn utf8_documents_report_utf8_code_page() {
    let mut editor = Editor::new();
    let mut out = [0u8; 8];
    let mut io = scintilla_core::MessageIO::new(&[], &mut out);
    assert_eq!(editor.dispatch(2137, 0, 0, &mut io), CP_UTF8 as isize);
}
