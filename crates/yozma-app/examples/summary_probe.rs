//! A made-up meeting, summarised by a backend on this computer in fake mode: the whole way from
//! the sealed database to the server and back. Nothing on the desktop is touched.
//!
//!     summary_probe <backend url> <new data dir> <person>

use std::path::Path;
use yozma_app::{CredentialChoice, Provider, open_store, probe_cloud_link, talks};
use yozma_core::Locale;
use yozma_store::{MeetingSide, MeetingTurn};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [url, data_dir, person] = &args[..] else { panic!("usage: summary_probe <url> <data dir> <person>") };
    let data_dir = Path::new(data_dir);
    let (link, runtime) = probe_cloud_link(url, data_dir, CredentialChoice::Memory);
    link.sign_in_fake(Provider::Google, person).expect("signing in to a backend in fake mode");

    let store = open_store(data_dir, CredentialChoice::Memory).expect("the database");
    let id = store.start_meeting().unwrap().expect("a key to seal with");
    let turns = [
        (MeetingSide::Them, Some(1), 2_000, "Sinovni qaçon boşlaymiz? Ön million söm ajratdik, Dilşod ham bor."),
        (MeetingSide::You, None, 9_000, "Duşanba kuni boşlayman. Dilşot juma kuni soat ön birda natijani yuboradi."),
        (MeetingSide::Them, Some(2), 16_000, "Yaxşi, hisobotni men yozaman."),
    ];
    for (side, person, start_ms, text) in turns {
        store.add_meeting_turn(id, &MeetingTurn { side, start_ms, text: text.into(), person }).unwrap();
    }
    store.name_meeting_person(id, 1, "Şahnoza").unwrap();
    let drafted = || println!("a draft:        {}", store.meeting(id).unwrap().unwrap().summary.unwrap_or_default());
    println!("while it is on: {:?}", runtime.block_on(talks::summarize(&store, &link, id, "general", Locale::UzLatin, drafted)));
    println!("what I missed:  {:?}", runtime.block_on(talks::ask(&store, &link, id, "", None, Locale::UzLatin)));
    store.end_meeting(id).unwrap();
    store.set_meeting_title(id, "").unwrap();
    println!("a name:         {:?}", runtime.block_on(talks::name(&store, &link, id, Locale::UzLatin)));
    println!("                {:?}", store.meeting(id).unwrap().unwrap().title);
    println!("after it:       {:?}", runtime.block_on(talks::summarize(&store, &link, id, "sales", Locale::UzLatin, drafted)));
    println!(
        "a question:     {:?}",
        runtime.block_on(talks::ask(&store, &link, id, "Sinovga qança pul ajratildi?", None, Locale::UzLatin))
    );
    println!("a command:      {:?}", runtime.block_on(talks::ask(&store, &link, id, "", Some("followUp".into()), Locale::UzLatin)));
    let meeting = store.meeting(id).unwrap().unwrap();
    println!("answers:        {:#?}", meeting.answers);
    println!("title:          {:?}\nsummary:        {}", meeting.title, meeting.summary.unwrap_or_default());
}
