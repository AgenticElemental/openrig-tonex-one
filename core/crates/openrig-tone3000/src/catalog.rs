//! What a search shows: the tones with those words, and the creators called that. TONE3000 looks
//! for a search's words in the tones and never in who made them, so a creator's name finds
//! nothing by itself (GitHub #154); their tones have to be asked for by username.

use pod_tone3000::{Client, Creator, Error, Page, Search, Tone};

/// The two questions a search asks TONE3000.
pub(crate) trait Catalog {
    fn tones(&mut self, s: &Search) -> Result<Page<Tone>, Error>;
    fn creators(&mut self, name: &str) -> Result<Vec<Creator>, Error>;
}

impl Catalog for Client {
    fn tones(&mut self, s: &Search) -> Result<Page<Tone>, Error> {
        self.search_with(s)
    }

    fn creators(&mut self, name: &str) -> Result<Vec<Creator>, Error> {
        Client::creators(self, name)
    }
}

/// What came of a search.
pub(crate) enum Found {
    /// Tones, and the search they answer: narrowed to a creator when the words were their name.
    Tones(Search, Page<Tone>),
    /// The creators whose name has the words in it.
    Creators(Vec<Creator>),
}

/// The creators last looked up, and by what name: sorting and filtering don't ask again.
#[derive(Default)]
pub(crate) struct Names(Option<(String, Vec<Creator>)>);

impl Names {
    /// Best effort: a search is no worse for not knowing.
    fn look_up(&mut self, catalog: &mut impl Catalog, words: &str) -> Vec<Creator> {
        if let Some((_, creators)) = self.0.as_ref().filter(|(w, _)| w == words) {
            return creators.clone();
        }
        let Ok(mut creators) = catalog.creators(words) else { return Vec::new() };
        creators.retain(|c| c.tones_count != Some(0));
        self.0 = Some((words.to_string(), creators.clone()));
        creators
    }
}

/// Whether `words` could be somebody's name, to not ask for every "marshall plexi 1959 crunch".
fn may_be_a_name(words: &str) -> bool {
    words.chars().filter(|c| c.is_alphanumeric()).count() >= 3 && words.split_whitespace().count() <= 3
}

/// Runs a new search, handing over each answer as soon as it's there. Words no tone has, but a
/// creator is called, give that creator's tones.
pub(crate) fn search(catalog: &mut impl Catalog, names: &mut Names, s: Search, mut found: impl FnMut(Found)) -> Result<(), Error> {
    let s = Search { page: 1, ..s };
    let page = catalog.tones(&s)?;
    if s.creator.is_some() || !may_be_a_name(s.words()) {
        found(Found::Tones(s, page));
        return Ok(());
    }
    if !page.data.is_empty() {
        let words = s.words().to_string();
        found(Found::Tones(s, page));
        found(Found::Creators(names.look_up(catalog, &words)));
        return Ok(());
    }
    let creators = names.look_up(catalog, s.words());
    let (s, page) = match creators.iter().find(|c| c.user.is_called(s.words())) {
        Some(c) => {
            let theirs = Search { creator: Some(c.user.clone()), ..s };
            let page = catalog.tones(&theirs)?;
            (theirs, page)
        }
        None => (s, page),
    };
    found(Found::Tones(s, page));
    found(Found::Creators(creators));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pod_tone3000::User;

    fn creator(username: &str, tones: u64) -> Creator {
        Creator { user: User { username: username.into(), ..User::default() }, tones_count: Some(tones) }
    }

    /// TONE3000 with one tone called "Plexi" and two creators, and what it was asked.
    #[derive(Default)]
    struct Fake {
        asked: Vec<String>,
        names_fail: bool,
    }

    impl Catalog for Fake {
        fn tones(&mut self, s: &Search) -> Result<Page<Tone>, Error> {
            let by = s.creator.as_ref().map_or(String::new(), |c| format!(" by {}", c.username));
            self.asked.push(format!("tones “{}”{by}", s.words()));
            let hit = s.creator.is_some() || s.words() == "plexi";
            let data = if hit { vec![Tone { id: 1, title: "Plexi".into(), ..Tone::default() }] } else { Vec::new() };
            Ok(Page { total: data.len() as u64, data, page: 1, total_pages: 1 })
        }

        fn creators(&mut self, name: &str) -> Result<Vec<Creator>, Error> {
            self.asked.push(format!("creators “{name}”"));
            if self.names_fail {
                return Err(Error::Http(429, String::new()));
            }
            let plain = name.replace(' ', "").to_lowercase();
            Ok([creator("AmalgamAudio", 213), creator("plexiguy", 4), creator("plexinobody", 0)].into_iter().filter(|c| c.user.username.to_lowercase().contains(&plain)).collect())
        }
    }

    /// The tones' search as "words/creator", how many tones, then the creators offered.
    fn run(fake: &mut Fake, names: &mut Names, s: Search) -> (String, usize, Vec<String>) {
        let mut got = (String::new(), 0, Vec::new());
        search(fake, names, s, |f| match f {
            Found::Tones(s, p) => got = (format!("{}/{}", s.words(), s.creator.as_ref().map_or("", |c| &c.username)), p.data.len(), Vec::new()),
            Found::Creators(c) => got.2 = c.into_iter().map(|c| c.user.username).collect(),
        })
        .unwrap();
        got
    }

    fn words(q: &str) -> Search {
        Search { query: q.into(), ..Search::default() }
    }

    #[test]
    fn a_creators_name_gives_their_tones() {
        for typed in ["amalgamaudio", "Amalgam Audio"] {
            let got = run(&mut Fake::default(), &mut Names::default(), words(typed));
            assert_eq!(got, ("/AmalgamAudio".into(), 1, vec!["AmalgamAudio".into()]), "{typed}");
        }
        // Part of a name: no guess, but the creator is offered.
        assert_eq!(run(&mut Fake::default(), &mut Names::default(), words("amalgam")), ("amalgam/".into(), 0, vec!["AmalgamAudio".into()]));
    }

    #[test]
    fn words_that_tones_have_stay_a_word_search() {
        let got = run(&mut Fake::default(), &mut Names::default(), words("plexi"));
        assert_eq!(got, ("plexi/".into(), 1, vec!["plexiguy".into()]), "creators with nothing to show aren't offered");
    }

    #[test]
    fn creators_are_looked_up_once_per_name_and_only_for_names() {
        let (mut fake, mut names) = (Fake::default(), Names::default());
        run(&mut fake, &mut names, words("plexi"));
        run(&mut fake, &mut names, Search { a2: true, ..words("plexi") });
        assert_eq!(fake.asked, ["tones “plexi”", "creators “plexi”", "tones “plexi”"]);
        fake.asked.clear();
        for q in ["", "ac", "marshall plexi 1959 crunch"] {
            run(&mut fake, &mut names, words(q));
        }
        run(&mut fake, &mut names, Search { creator: Some(creator("AmalgamAudio", 213).user), ..words("plexi") });
        assert!(fake.asked.iter().all(|a| a.starts_with("tones")), "{:?}", fake.asked);
    }

    #[test]
    fn a_failed_lookup_leaves_the_search_as_it_was_and_is_asked_again() {
        let (mut fake, mut names) = (Fake { names_fail: true, ..Fake::default() }, Names::default());
        assert_eq!(run(&mut fake, &mut names, words("amalgamaudio")), ("amalgamaudio/".into(), 0, vec![]));
        fake.names_fail = false;
        assert_eq!(run(&mut fake, &mut names, words("amalgamaudio")).0, "/AmalgamAudio");
    }
}
