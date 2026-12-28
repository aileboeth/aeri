//! QQ Music's lyrics, asked for directly: its search, then the lyrics of the recording that
//! matches, word-timed (QRC) where it has them, with its Chinese translation and its
//! romanization. No account or key.
//!
//! The lyrics come as hex: encrypted with a triple DES that isn't quite the standard one
//! ([`decrypt_block`]), then deflated.

use std::io::Read;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::{Line, Lyrics, Provider, Query};

const API: &str = "https://u.y.qq.com/cgi-bin/musicu.fcg";
/// The suggestions its website shows while a search is typed.
const SUGGESTIONS: &str = "https://c.y.qq.com/splcloud/fcgi-bin/smartbox_new.fcg";

/// When the search last turned this connection down, as it does after many in a short time.
/// It's let be for `SEARCH_REST`: the suggestions find most songs too.
static SEARCH_REFUSED: Mutex<Option<Instant>> = Mutex::new(None);
const SEARCH_REST: Duration = Duration::from_secs(5 * 60);

/// The most a song's lyrics may unpack to.
const MAX_TEXT: u64 = 4 * 1024 * 1024;

/// How many releases of a recording are asked for word-timed lyrics.
const RELEASES: usize = 3;

pub(super) async fn fetch(http: &reqwest::Client, q: &Query<'_>) -> anyhow::Result<Vec<Lyrics>> {
    let (Some(duration), false) = (q.duration, q.main_artist.trim().is_empty()) else { return Ok(vec![]) };
    let duration = duration.saturating_mul(1000);
    let title = super::title_before_translation(q.bare_song);
    let hits = hits(&search(http, title.as_deref().unwrap_or(q.bare_song), q.main_artist).await?);
    // The first release's lyrics, unless another has each word timed.
    let mut best: Vec<Lyrics> = vec![];
    for id in super::netease_matches(&hits, q.bare_song, q.main_artist, duration).into_iter().take(RELEASES) {
        let hit = hits.as_array().into_iter().flatten().find(|h| h["id"] == id);
        let name = |v: Option<&Value>| v.and_then(|v| v["name"].as_str()).unwrap_or_default().to_owned();
        let (title, artist) = (name(hit), name(hit.and_then(|h| h["ar"].get(0))));
        let data = ask(http, "music.musichallSong.PlayLyricInfo", "GetPlayLyricInfo", json!({
            "songID": id, "type": -1, "format": "json", "crypt": 1, "ct": 19, "cv": 1873, "interval": 0,
            "lrc_t": 0, "qrc": 1, "qrc_t": 0, "trans": 1, "trans_t": 0, "roma": 1, "roma_t": 0,
        }))
        .await;
        let data = match data {
            Ok(data) => data,
            // Another release's lyrics are only a chance of better ones.
            Err(e) if !best.is_empty() => {
                log::info!("QQ Music: another release's lyrics: {e:#}");
                break;
            }
            Err(e) => return Err(e),
        };
        let text = |k: &str| decode(data[k].as_str().unwrap_or_default());
        let got = lyrics(&text("lyric"), &text("trans"), &text("roma"), duration.min(i32::MAX as u32) as i32, (&title, &artist));
        let word = got.iter().any(|l| l.provider == Provider::QqWord);
        if word || best.is_empty() {
            best = got;
        }
        if word {
            break;
        }
    }
    Ok(best)
}

/// The songs found for a title and its artist, from the search, or where that doesn't
/// answer, the suggestions.
async fn search(http: &reqwest::Client, title: &str, artist: &str) -> anyhow::Result<Value> {
    let query = format!("{title} {artist}");
    let resting = SEARCH_REFUSED.lock().unwrap().is_some_and(|at| at.elapsed() < SEARCH_REST);
    if !resting {
        let param = json!({ "grp": 1, "num_per_page": 10, "page_num": 1, "query": query, "search_type": 0 });
        match ask(http, "music.search.SearchCgiService", "DoSearchForQQMusicDesktop", param).await {
            Ok(mut found) => return Ok(found["body"]["song"]["list"].take()),
            Err(e) => {
                log::info!("QQ Music: the search failed, asking for suggestions: {e:#}");
                *SEARCH_REFUSED.lock().unwrap() = Some(Instant::now());
            }
        }
    }
    // An artist's name in another script ("Jay Chou") finds nothing there: the title alone.
    match suggested(http, &query).await? {
        Value::Null => suggested(http, title).await,
        found => Ok(found),
    }
}

/// The songs suggested for `query` (`Null`: none), as the search lists them: suggestions have no length to
/// match by, so it's asked for, all of them in one call.
async fn suggested(http: &reqwest::Client, query: &str) -> anyhow::Result<Value> {
    let found: Value = http
        .get(SUGGESTIONS)
        .query(&[("format", "json"), ("key", query)])
        .header(reqwest::header::REFERER, "https://y.qq.com")
        .header(reqwest::header::USER_AGENT, "Mozilla/5.0")
        .timeout(Duration::from_secs(4))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let mids: Vec<&str> = found["data"]["song"]["itemlist"].as_array().into_iter().flatten().filter_map(|s| s["mid"].as_str()).collect();
    if mids.is_empty() {
        return Ok(Value::Null);
    }
    let mut body = json!({});
    for (i, mid) in mids.iter().enumerate() {
        body[format!("song{i}")] = json!({ "module": "music.pf_song_detail_svr", "method": "get_song_detail_yqq", "param": { "song_type": 0, "song_id": 0, "song_mid": mid } });
    }
    let mut answers = call(http, body).await?;
    Ok((0..mids.len()).map(|i| answers[format!("song{i}")]["data"]["track_info"].take()).collect())
}

/// One request of the API: its answer's `data`.
async fn ask(http: &reqwest::Client, module: &str, method: &str, param: Value) -> anyhow::Result<Value> {
    let mut v = call(http, json!({ "req": { "module": module, "method": method, "param": param } })).await?;
    let code = v["req"]["code"].as_i64().unwrap_or(-1);
    anyhow::ensure!(code == 0, "QQ Music answered {method} with {code}");
    Ok(v["req"]["data"].take())
}

/// The API's answers to the requests in `body`, by the names they have there.
async fn call(http: &reqwest::Client, mut body: Value) -> anyhow::Result<Value> {
    body["comm"] = json!({ "ct": "19", "cv": "1859", "uin": "0" });
    let v: Value = http
        .post(API)
        .header(reqwest::header::REFERER, "https://y.qq.com")
        .header(reqwest::header::USER_AGENT, "Mozilla/5.0")
        .timeout(Duration::from_secs(4))
        .json(&body)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let code = v["code"].as_i64().unwrap_or(-1);
    anyhow::ensure!(code == 0, "QQ Music answered {code}");
    Ok(v)
}

/// QQ Music's search hits as `netease_matches` reads them. An artist's name in another
/// script comes in brackets ("周杰伦 (Jay Chou)"), and so does a title's translation.
fn hits(list: &Value) -> Value {
    let other = |s: &str| s.split_once('(').and_then(|(_, o)| o.trim_end().strip_suffix(')')).map(str::to_owned);
    let songs = list.as_array().into_iter().flatten().flat_map(|s| std::iter::once(s).chain(s["grp"].as_array().into_iter().flatten()));
    songs
        .map(|s| {
            let title = s["title"].as_str().or_else(|| s["name"].as_str()).unwrap_or_default();
            let artists: Vec<Value> = s["singer"].as_array().into_iter().flatten().map(|a| json!({ "name": a["name"], "alias": other(a["title"].as_str().unwrap_or_default()).into_iter().collect::<Vec<_>>() })).collect();
            json!({
                "id": s["id"],
                "name": title,
                "alias": super::title_before_translation(title).into_iter().collect::<Vec<_>>(),
                "dt": s["interval"].as_u64().map(|secs| secs * 1000),
                "ar": artists,
            })
        })
        .collect()
}

/// What stands for lyrics where there are none, and a translation's copyright line.
fn notice(t: &str) -> bool {
    let t = t.trim();
    t.is_empty() || t == "//" || t.contains("翻译作品的著作权") || (t.contains("纯音乐") && t.contains("欣赏")) || t.contains("没有填词")
}

/// A song's lyrics from its decoded texts: `main` is QRC, or LRC for a song without timed
/// words, `trans` LRC and `roma` QRC. `song` is its title and artist there, which the first
/// lines repeat.
fn lyrics(main: &str, trans: &str, roma: &str, song_ms: i32, song: (&str, &str)) -> Vec<Lyrics> {
    let word = main.contains("LyricContent=\"");
    let (mut lines, writers) = if word {
        (super::parse_qrc(main, song_ms, Some(song)), super::qrc_songwriters(main))
    } else {
        (super::parse_lrc(main, song_ms), super::lrc_songwriters(main))
    };
    lines.retain(|l| l.instrumental || !notice(&l.text));
    let trans: Vec<Line> = super::parse_lrc(trans, song_ms).into_iter().filter(|l| !notice(&l.text)).collect();
    super::attach_extras(&mut lines, &trans, false);
    super::attach_extras(&mut lines, &roman_lines(roma), true);
    let provider = if word { Provider::QqWord } else { Provider::QqSynced };
    // Lines without times aren't worth more than the other sources' plain ones.
    Lyrics::new(provider, lines, None, writers).filter(|l| l.sync != super::Sync::None && super::usable(l)).into_iter().collect()
}

/// A romanization's lines: QRC, with a syllable for each word.
fn roman_lines(text: &str) -> Vec<Line> {
    super::qrc_content(text)
        .lines()
        .filter_map(|l| {
            let (start, dur, rest) = super::qrc_header(l.trim())?;
            let words: String = super::qrc_syllables(rest).into_iter().map(|s| s.0).collect();
            let text = words.split_whitespace().collect::<Vec<_>>().join(" ");
            (!text.is_empty()).then(|| Line { start, dur, text, ..Default::default() })
        })
        .collect()
}

/// The text in `hex`, empty when it isn't any.
fn decode(hex: &str) -> String {
    let nibble = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
    let bytes: Option<Vec<u8>> = hex.as_bytes().chunks(2).map(|c| Some(nibble(c[0])? << 4 | nibble(*c.get(1)?)?)).collect();
    let Some(mut bytes) = bytes else { return String::new() };
    let keys = [subkeys(&KEY[16..], false), subkeys(&KEY[8..16], true), subkeys(&KEY[..8], false)];
    for block in bytes.as_chunks_mut::<8>().0 {
        *block = keys.iter().fold(*block, crypt_block);
    }
    // What's read before an error is kept: the padding can cut the end off.
    let mut out = Vec::new();
    let _ = flate2::read::ZlibDecoder::new(bytes.as_slice()).take(MAX_TEXT).read_to_end(&mut out);
    String::from_utf8_lossy(&out).into_owned()
}

/// QQ Music's key: the same in every client.
const KEY: &[u8; 24] = b"!@#)(*$%123ZXC!@!@#)(NHL";

/// DES's tables, but for two values that differ from the standard's: `SBOX[1][23]` (14 there)
/// and `SBOX[3][53]` (1 there).
#[rustfmt::skip]
const SBOX: [[u8; 64]; 8] = [
    [
        14, 4, 13, 1, 2, 15, 11, 8, 3, 10, 6, 12, 5, 9, 0, 7, 0, 15, 7, 4, 14, 2, 13, 1, 10, 6, 12, 11, 9, 5, 3, 8,
        4, 1, 14, 8, 13, 6, 2, 11, 15, 12, 9, 7, 3, 10, 5, 0, 15, 12, 8, 2, 4, 9, 1, 7, 5, 11, 3, 14, 10, 0, 6, 13,
    ],
    [
        15, 1, 8, 14, 6, 11, 3, 4, 9, 7, 2, 13, 12, 0, 5, 10, 3, 13, 4, 7, 15, 2, 8, 15, 12, 0, 1, 10, 6, 9, 11, 5,
        0, 14, 7, 11, 10, 4, 13, 1, 5, 8, 12, 6, 9, 3, 2, 15, 13, 8, 10, 1, 3, 15, 4, 2, 11, 6, 7, 12, 0, 5, 14, 9,
    ],
    [
        10, 0, 9, 14, 6, 3, 15, 5, 1, 13, 12, 7, 11, 4, 2, 8, 13, 7, 0, 9, 3, 4, 6, 10, 2, 8, 5, 14, 12, 11, 15, 1,
        13, 6, 4, 9, 8, 15, 3, 0, 11, 1, 2, 12, 5, 10, 14, 7, 1, 10, 13, 0, 6, 9, 8, 7, 4, 15, 14, 3, 11, 5, 2, 12,
    ],
    [
        7, 13, 14, 3, 0, 6, 9, 10, 1, 2, 8, 5, 11, 12, 4, 15, 13, 8, 11, 5, 6, 15, 0, 3, 4, 7, 2, 12, 1, 10, 14, 9,
        10, 6, 9, 0, 12, 11, 7, 13, 15, 1, 3, 14, 5, 2, 8, 4, 3, 15, 0, 6, 10, 10, 13, 8, 9, 4, 5, 11, 12, 7, 2, 14,
    ],
    [
        2, 12, 4, 1, 7, 10, 11, 6, 8, 5, 3, 15, 13, 0, 14, 9, 14, 11, 2, 12, 4, 7, 13, 1, 5, 0, 15, 10, 3, 9, 8, 6,
        4, 2, 1, 11, 10, 13, 7, 8, 15, 9, 12, 5, 6, 3, 0, 14, 11, 8, 12, 7, 1, 14, 2, 13, 6, 15, 0, 9, 10, 4, 5, 3,
    ],
    [
        12, 1, 10, 15, 9, 2, 6, 8, 0, 13, 3, 4, 14, 7, 5, 11, 10, 15, 4, 2, 7, 12, 9, 5, 6, 1, 13, 14, 0, 11, 3, 8,
        9, 14, 15, 5, 2, 8, 12, 3, 7, 0, 4, 10, 1, 13, 11, 6, 4, 3, 2, 12, 9, 5, 15, 10, 11, 14, 1, 7, 6, 0, 8, 13,
    ],
    [
        4, 11, 2, 14, 15, 0, 8, 13, 3, 12, 9, 7, 5, 10, 6, 1, 13, 0, 11, 7, 4, 9, 1, 10, 14, 3, 5, 12, 2, 15, 8, 6,
        1, 4, 11, 13, 12, 3, 7, 14, 10, 15, 6, 8, 0, 5, 9, 2, 6, 11, 13, 8, 1, 4, 10, 7, 9, 5, 0, 15, 14, 2, 3, 12,
    ],
    [
        13, 2, 8, 4, 6, 15, 11, 1, 10, 9, 3, 14, 5, 0, 12, 7, 1, 15, 13, 8, 10, 3, 7, 4, 12, 5, 6, 11, 0, 14, 9, 2,
        7, 11, 4, 1, 9, 12, 14, 2, 0, 6, 10, 13, 15, 3, 5, 8, 2, 1, 14, 7, 4, 10, 8, 13, 15, 12, 9, 0, 3, 5, 6, 11,
    ],
];

/// Where each of the round's output bits comes from.
const P: [u32; 32] = [15, 6, 19, 20, 28, 11, 27, 16, 0, 14, 22, 25, 4, 17, 30, 9, 1, 7, 23, 13, 31, 26, 2, 8, 18, 12, 29, 5, 21, 10, 3, 24];

const SHIFTS: [u32; 16] = [1, 1, 2, 2, 2, 2, 2, 2, 1, 2, 2, 2, 2, 2, 2, 1];
const KEY_C: [u32; 28] = [56, 48, 40, 32, 24, 16, 8, 0, 57, 49, 41, 33, 25, 17, 9, 1, 58, 50, 42, 34, 26, 18, 10, 2, 59, 51, 43, 35];
const KEY_D: [u32; 28] = [62, 54, 46, 38, 30, 22, 14, 6, 61, 53, 45, 37, 29, 21, 13, 5, 60, 52, 44, 36, 28, 20, 12, 4, 27, 19, 11, 3];
const KEY_PICK: [u32; 48] = [
    13, 16, 10, 23, 0, 4, 2, 27, 14, 5, 20, 9, 22, 18, 11, 3, 25, 7, 15, 6, 26, 19, 12, 1, //
    40, 51, 30, 36, 46, 54, 29, 39, 50, 44, 32, 47, 43, 48, 38, 55, 33, 52, 45, 41, 49, 35, 28, 31,
];

/// Bit `n` of a block, which is two little-endian words here rather than eight bytes in order.
fn bit(block: &[u8], n: u32) -> u32 {
    u32::from(block[(n / 32 * 4 + 3 - n % 32 / 8) as usize] >> (7 - n % 8) & 1)
}

/// Bit `n` of a word, from its top.
fn word_bit(w: u32, n: u32) -> u32 {
    w >> (31 - n) & 1
}

/// The 16 rounds' keys, each as the eight six-bit pieces its tables take.
fn subkeys(key: &[u8], encrypt: bool) -> [[u8; 8]; 16] {
    let half = |from: &[u32; 28]| from.iter().enumerate().fold(0, |w, (i, &n)| w | bit(key, n) << (31 - i));
    let (mut c, mut d) = (half(&KEY_C), half(&KEY_D));
    let mut out = [[0; 8]; 16];
    for (i, shift) in SHIFTS.into_iter().enumerate() {
        for w in [&mut c, &mut d] {
            *w = (*w << shift | *w >> (28 - shift)) & 0xFFFF_FFF0;
        }
        let round = &mut out[if encrypt { i } else { 15 - i }];
        for (j, &n) in KEY_PICK.iter().enumerate() {
            // 27, where the standard has 28: the clients' own slip, needed to read theirs.
            let b = if j < 24 { word_bit(c, n) } else { word_bit(d, n - 27) };
            round[j / 6] |= (b as u8) << (5 - j % 6);
        }
    }
    out
}

fn round(state: u32, key: &[u8; 8]) -> u32 {
    let mut s = 0;
    for (i, (table, k)) in SBOX.iter().zip(key).enumerate() {
        // Six bits of the state, the first and last shared with the pieces beside it.
        let six = (state.rotate_left((4 * i as u32 + 31) % 32) >> 26) as u8 ^ k;
        let at = six & 32 | (six & 31) >> 1 | (six & 1) << 4;
        s = s << 4 | u32::from(table[at as usize]);
    }
    P.iter().fold(0, |w, &n| w << 1 | word_bit(s, n))
}

/// One DES of a block, either way: that's in the order of `keys`.
fn crypt_block(block: [u8; 8], keys: &[[u8; 8]; 16]) -> [u8; 8] {
    let half = |first: u32| (0..32).fold(0, |w, i| w << 1 | bit(&block, first + i / 8 * 2 - i % 8 * 8));
    let (mut a, mut b) = (half(57), half(56));
    for key in keys {
        (a, b) = (b, a ^ round(b, key));
    }
    // The last round doesn't swap.
    (a, b) = (b, a);
    std::array::from_fn(|i| {
        let n = if i < 4 { i as u32 + 4 } else { i as u32 - 4 };
        (0..4).fold(0, |byte, k| byte << 2 | (word_bit(b, n + 8 * k) << 1 | word_bit(a, n + 8 * k)) as u8)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Made for this test with the clients' own cipher: a word-timed line, its translation
    /// and its romanization.
    const MAIN: &str = include_str!("testdata/qq_main.hex");

    #[test]
    fn an_encrypted_answer_reads() {
        let text = decode(MAIN.trim());
        assert!(text.starts_with("<?xml") && text.contains("LyricContent=\"[ti:測試]") && text.ends_with("</QrcInfos>"), "{text}");
        for bad in ["", "0", "zz", "00", "0011223344556677"] {
            assert_eq!(decode(bad), "", "{bad:?}");
        }
    }

    #[test]
    fn word_timed_lyrics_take_their_translation_and_romanization() {
        let main = decode(MAIN.trim());
        let trans = "[ti:测试]\n[00:00.00]//\n[00:01.00]一行测试\n[00:03.00]//\n";
        let roma = "<QrcInfos><Lyric_1 LyricType=\"1\" LyricContent=\"[1000,900]tesuto (1000,400)no (1400,200)gyou (1600,300)\n\"/></QrcInfos>";
        let got = lyrics(&main, trans, roma, 6000, ("測試", "某人"));
        assert_eq!(got.iter().map(|l| (l.provider, l.sync)).collect::<Vec<_>>(), [(Provider::QqWord, super::super::Sync::Word)]);
        // The title and writer lines aren't sung.
        let sung: Vec<&Line> = got[0].lines.iter().filter(|l| !l.instrumental).collect();
        assert_eq!(sung.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["テストの行", "second line"]);
        assert_eq!(sung[0].translations, [("zh-Hans".to_owned(), "一行测试".to_owned())]);
        assert_eq!(sung[0].romanization.as_deref(), Some("tesuto no gyou"));
        assert_eq!(sung[0].parts.len(), 3);
        assert!(sung[1].translations.is_empty() && sung[1].romanization.is_none());
        assert_eq!(got[0].songwriters, ["某人"]);
    }

    #[test]
    fn line_timed_lyrics_are_their_own_source_and_instrumentals_have_none() {
        let got = lyrics("[00:01.00]One\n[00:03.00]Two", "", "", 5000, ("T", "A"));
        assert_eq!(got.iter().map(|l| l.provider).collect::<Vec<_>>(), [Provider::QqSynced]);
        assert!(lyrics("[00:00.00]此歌曲为没有填词的纯音乐，请您欣赏", "", "", 5000, ("T", "A")).is_empty());
        assert!(lyrics("", "", "", 5000, ("T", "A")).is_empty());
    }

    #[test]
    fn hits_match_by_other_names_and_in_traditional_characters() {
        let song = |id: u64, title: &str, artist: &str, full: &str, secs: u64| json!({ "id": id, "name": title, "title": title, "interval": secs, "singer": [{ "name": artist, "title": full }] });
        let list = json!([
            song(1, "晴天", "周杰伦", "周杰伦 (Jay Chou)", 269),
            song(2, "晴天 (Live)", "周杰伦", "周杰伦 (Jay Chou)", 269),
            song(3, "夜に駆ける (向夜晚奔去)", "YOASOBI", "YOASOBI", 261),
            song(4, "告白气球", "周杰伦", "周杰伦", 215),
        ]);
        let first = |title: &str, artist: &str, ms: u32| super::super::netease_matches(&hits(&list), title, artist, ms).first().copied();
        assert_eq!(first("晴天", "Jay Chou", 270_000), Some(1));
        assert_eq!(first("晴天 (Live)", "周杰伦", 270_000), Some(2));
        assert_eq!(first("夜に駆ける", "YOASOBI", 261_000), Some(3));
        assert_eq!(first("晴天", "Someone Else", 272_000), None);
        #[cfg(windows)]
        assert_eq!(first("告白氣球", "周杰倫", 215_000), Some(4));
    }

    /// Against the real service: `cargo test -- --ignored qq_live --nocapture`
    #[tokio::test]
    #[ignore]
    async fn qq_live() {
        let http = reqwest::Client::new();
        for (song, artist, secs) in [("晴天", "Jay Chou", 270), ("告白氣球", "周杰倫", 215), ("Lemon", "Kenshi Yonezu", 256), ("Shape of You", "Ed Sheeran", 234), ("夜に駆ける", "YOASOBI", 261)] {
            let q = Query { video_id: "", song, artist, album: None, duration: Some(secs), bare_song: song, main_artist: artist };
            let t = std::time::Instant::now();
            let got = fetch(&http, &q).await.unwrap();
            println!("== {song} · {artist} ({:?})", t.elapsed());
            for l in &got {
                let sung: Vec<&Line> = l.lines.iter().filter(|x| !x.instrumental).collect();
                println!("{:?} {:?}, {} lines, {} translated, {} romanized", l.provider, l.sync, sung.len(), sung.iter().filter(|x| !x.translations.is_empty()).count(), sung.iter().filter(|x| x.romanization.is_some()).count());
                println!("  first: {:?} at {} ms", sung[0].text.chars().take(12).collect::<String>(), sung[0].start);
            }
            assert!(!got.is_empty(), "{song}");
            *SEARCH_REFUSED.lock().unwrap() = Some(Instant::now());
            let list = search(&http, song, artist).await.unwrap();
            *SEARCH_REFUSED.lock().unwrap() = None;
            let found = super::super::netease_matches(&hits(&list), song, artist, secs * 1000);
            println!("  suggestions: {found:?}");
            assert!(!found.is_empty(), "{song}");
        }
    }
}
