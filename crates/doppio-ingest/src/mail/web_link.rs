//! The link to the web version of a mail, and the line around it.

use std::rc::Rc;

use url::Url;

use super::blocks::{Block, Format, NEAR_THE_START, Para, Piece, is_separator};
use crate::text::words;

const NEAR_THE_END: usize = 12;

/// What a link to the web version of a mail says.
const WEB_VERSION: &[&str] = &[
    "in your browser",
    "in browser",
    "in a browser",
    "in web browser",
    "in your web browser",
    "in a web browser",
    "web version",
    "webversion",
    "web page version",
    "view online",
    "read online",
    "view it online",
    "read it online",
    "online version",
    "view on web",
    "view on the web",
    "read on the web",
    "open in web",
    "as a web page",
    "as a webpage",
    "im browser",
    "in ihrem browser",
    "in deinem browser",
    "online ansehen",
    "online lesen",
    "onlineversion",
    "online-version",
    "dans le navigateur",
    "dans votre navigateur",
    "dans un navigateur",
    "version en ligne",
    "lire en ligne",
    "version web",
    "en el navegador",
    "en tu navegador",
    "en su navegador",
    "versi\u{f3}n web",
    "ver online",
    "no navegador",
    "no seu navegador",
    "vers\u{e3}o web",
    "nel browser",
    "nel tuo browser",
    "versione web",
    "versione online",
    "in je browser",
    "in uw browser",
    "in de browser",
    "webversie",
    "online bekijken",
    "bekijk online",
    "w przegl\u{105}darce",
    "i webbl\u{e4}saren",
    "i browseren",
    "i nettleseren",
    "\u{30d6}\u{30e9}\u{30a6}\u{30b6}\u{3067}",
    "web\u{7248}",
    "\u{30a6}\u{30a7}\u{30d6}\u{7248}",
];

/// The words that lines with such a link are made of, besides the phrases above. A line with any
/// other word says something of its own.
const AROUND_WEB_VERSION: &str = "
    a an and are as at button can cannot click correctly display displayed displaying e edition
    email emails full having here if image images in is issue issues it letter link mail message my
    newsletter not on online open or our page please post problem problems properly read reading
    see seeing show the this to trouble unable version view viewing visit web webpage with you
    your can't isn't doesn't don't aren't e-mail e-mails
    als angezeigt anschauen anzeigen ansehen bitte betrachten dargestellt der die diese dieser
    dieses diesen falls hier ihnen ihr im klicke klicken korrekt lesen nachricht nicht \u{f6}ffnen
    probleme richtig sehen sie um wenn wird zu zum zur
    acc\u{e9}der affiche afficher ce cet cette cliquez consulter correctement courriel dans de des
    en est ici il la le les lettre lien lire ne ouvrir pas pour s'affiche si sur voir vous
    abrir aqu\u{ed} bien bolet\u{ed}n clic con correctamente correo el ena este esta haga leer lo
    mensaje no para problemas puede puedes pulse ver visualizar
    abra aqui clique consegue corretamente esse mensagem n\u{e3}o o se
    apri clicca correttamente di leggi leggere messaggio non puoi qui questa questo vedi
    visualizza visualizzare
    bekijk bekijken bericht deze goed het kunt lees lezen niet nieuwsbrief of openen te u wordt
    otw\u{f3}rz t\u{119} wiadomo\u{15b}\u{107} zobacz
    det detta e-post e-posten h\u{e4}r i l\u{e4}s \u{f6}ppna visa
    \u{e5}bn dette denne her l\u{e6}s mailen nyhedsbrev nyhedsbrevet nyhetsbrev nyhetsbrevet
    \u{e5}pne vis
";
/// The same for Japanese, which has no spaces between words.
const AROUND_WEB_VERSION_JA: &[&str] = &[
    "\u{8868}\u{793a}\u{3055}\u{308c}\u{306a}\u{3044}",
    "\u{6b63}\u{3057}\u{304f}",
    "\u{65b9}",
    "\u{672c}",
    "\u{304c}",
    "\u{8868}\u{793a}\u{3059}\u{308b}",
    "\u{8868}\u{793a}",
    "\u{958b}\u{304f}",
    "\u{898b}\u{308b}",
    "\u{8aad}\u{3080}",
    "\u{3053}\u{3061}\u{3089}",
    "\u{3053}\u{306e}",
    "\u{30e1}\u{30fc}\u{30eb}",
    "\u{3092}",
    "\u{306f}",
    "\u{3067}",
];

/// The text without links that show their own address, as those in plain text do.
fn text_without_addresses(para: &Para) -> String {
    let mut out = String::new();
    for piece in &para.pieces {
        match piece {
            Piece::Text(
                text,
                Format {
                    link: Some(link), ..
                },
            ) if text.contains('.') && link.contains(text.trim()) => {}
            Piece::Text(text, _) => out.push_str(text),
            Piece::Image(..) | Piece::Break => out.push(' '),
        }
    }
    out
}

/// Whether the text is about the web version of the mail and about nothing else.
fn is_about_web_version(text: &str) -> bool {
    let mut text = words(text).to_lowercase().replace('\u{2019}', "'");
    if !WEB_VERSION.iter().any(|phrase| text.contains(phrase)) {
        return false;
    }
    for phrase in WEB_VERSION.iter().chain(AROUND_WEB_VERSION_JA) {
        text = text.replace(phrase, " ");
    }
    text.split(|c: char| !(c.is_alphanumeric() || matches!(c, '\'' | '-')))
        .map(|word| word.trim_matches(['\'', '-']))
        .filter(|word| !word.is_empty())
        .all(|word| {
            AROUND_WEB_VERSION
                .split_whitespace()
                .any(|known| known == word)
        })
}

pub fn web_address(link: &str) -> Option<Url> {
    Url::parse(link)
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https"))
}

/// The words of a link, and whether it stands apart from the text around it: that text ends at
/// a separator or a line break, or is a link itself.
fn words_of(para: &Para, link: &Rc<str>) -> (String, bool) {
    let has_link = |piece: &Piece| match piece {
        Piece::Text(_, format) => format.link.as_ref() == Some(link),
        _ => false,
    };
    let pieces = &para.pieces;
    let words = pieces
        .iter()
        .filter(|piece| has_link(piece))
        .filter_map(|piece| match piece {
            Piece::Text(text, _) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    let first = pieces.iter().position(has_link).unwrap_or(0);
    let last = pieces.iter().rposition(has_link).unwrap_or(0);
    let unlinked = |piece: &Piece| match piece {
        Piece::Text(text, format) if format.link.is_none() => Some(text.trim().to_owned()),
        _ => None,
    };
    let before: String = pieces[..first]
        .iter()
        .rev()
        .map_while(unlinked)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let after: String = pieces[last + 1..].iter().map_while(unlinked).collect();
    let apart = before.chars().next_back().is_none_or(is_separator)
        && after.chars().next().is_none_or(is_separator);
    (words, apart)
}

/// Finds the link to the web version and removes it, since the reader has its own. If in doubt
/// the line stays, because losing something that was written is worse.
pub fn take_web_link(blocks: &mut Vec<Block>) -> Option<Url> {
    let count = blocks.len();
    let start = 0..count.min(NEAR_THE_START);
    let end = count.saturating_sub(NEAR_THE_END).max(start.end)..count;
    for at in start.chain(end) {
        let Block::Para(para) = &mut blocks[at] else {
            continue;
        };
        let links = para.links();
        let text = para.text();
        let all_about_it = links.len() == 1 && is_about_web_version(&text_without_addresses(para));
        let named = links.iter().find(|link| {
            let (words, apart) = words_of(para, link);
            (apart || all_about_it) && is_about_web_version(&words)
        });
        if let Some(link) = named {
            let Some(url) = web_address(link) else {
                continue;
            };
            let link = link.clone();
            para.pieces.retain(|piece| {
                !matches!(piece, Piece::Text(_, format) if format.link.as_ref() == Some(&link))
            });
            para.trim(is_separator);
            // "Trouble reading this?" says nothing without its link.
            if para.is_empty() || para.links().is_empty() && text.contains('?') {
                blocks.remove(at);
            }
            return Some(url);
        }
        if let [link] = links.as_slice()
            && all_about_it
            && let Some(url) = web_address(link)
        {
            blocks.remove(at);
            return Some(url);
        }
    }
    None
}
