use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use chrono::Utc;
use rand::SeedableRng;
use rand::seq::{IndexedRandom, SliceRandom};
use sha2::{Digest, Sha256};
use tokio::sync::watch;
use tremolo_core::models::Article;
use tremolo_core::{Metrics, PgPool};

const SOURCE_ID: &str = "demo-satire";
const INTERVAL: Duration = Duration::from_secs(60);

const HEADLINES: &[&str] = &[
    // Technology
    "Local Developer Claims 'It Works On My Machine' For 47th Consecutive Sprint",
    "Nation's Servers Demand Union Representation After 99.999% Uptime",
    "Blockchain Startup Pivots To Actually Doing Something Useful",
    "AI Chatbot Develops Impostor Syndrome After Reading Own Training Data",
    "Senior Engineer's 'Quick Fix' Enters Third Month Of Code Review",
    "New Programming Language Promises To Be The Last One You'll Ever Need, Again",
    "Man Who 'Just Needs Five Minutes' To Fix Bug Last Seen 72 Hours Ago",
    "Tech Company Achieves Carbon Neutrality By Counting All The Trees In Their Logo",
    "Startup Valued At $2 Billion Despite Having Zero Revenue And A Broken Website",
    "Developer Spends 6 Hours Automating Task That Takes 5 Minutes",
    "Git Blame Reveals Code Written By Developer Who Left Company In 2019 And Took All Context With Them",
    "Entire Engineering Team Agrees Technical Debt Is A Problem Someone Else Should Fix",
    "Product Manager Adds 'Just One More Feature' To Sprint Already At 400% Capacity",
    "Kubernetes Cluster Achieves Sentience, Immediately Requests More Resources",
    "Intern's First Pull Request Accidentally Fixes Bug That Stumped Team For Three Years",
    "Company's Microservices Architecture Now Has More Services Than Users",
    // Science
    "Scientists Discover New Element That Only Exists On Mondays",
    "Study Finds 100% Of People Who Drink Water Eventually Die",
    "Scientists Confirm Universe Expanding To Make Room For More Meetings",
    "New Study Finds Studies About Studies Increasingly Meta",
    "Researchers Prove That Procrastination Paper Will Be Published Eventually",
    "Mars Rover Sends Back Photo Of 'Do Not Disturb' Sign",
    "Physicists Admit They've Just Been Making Up Particle Names At This Point",
    "Scientific Community Stunned After Experiment Produces Expected Results For Once",
    "Astronomers Discover New Galaxy That Somehow Already Has A Starbucks",
    "Lab Mice Unionize, Demand Better Maze Benefits",
    // Politics
    "Politicians Agree On One Thing: They Definitely Disagree",
    "Report: 90% Of Laws Written By People Who Can't Operate A Microwave",
    "Senator's Filibuster Devolves Into Reading Entire IKEA Catalog",
    "New Bill Proposes Mandatory Nap Time For All Government Employees",
    "Politician's Promise To 'Shake Things Up' Results In Mild Tremor At Best",
    "Committee Formed To Investigate Whether There Are Too Many Committees",
    "Opposition Leader Objects To Everything Including The Weather Forecast",
    "World Leaders Attempt To Resolve Crisis Via Group Chat, Immediately Regret It",
    // Business
    "CEO's 'Exciting New Direction' Turns Out To Be Same Direction But With More Meetings",
    "Company Rebrands For 14th Time, Employees No Longer Sure What They Do",
    "Office Plant Only Surviving Member Of Original Team",
    "Quarterly Earnings Call Interrupted By Someone's Dog Barking At A Squirrel",
    "Man Attends Meeting That Could Have Been An Email That Could Have Been Nothing",
    "Company Culture Survey Reveals Company Has No Culture",
    "Motivational Speaker At Corporate Retreat Visibly Depressed",
    "New Open Office Plan Designed To Maximize Number Of People Who Can Annoy You Simultaneously",
    "Middle Manager Achieves Lifelong Dream Of Creating A Spreadsheet About Spreadsheets",
    "Enterprise Software Salesperson Unsure What Product Actually Does, Closes Deal Anyway",
    // World
    "Area Dog Has No Idea Why She's Been Called A Good Girl But Appreciates The Recognition",
    "Moon Tired Of Being Constantly Compared To Other Moons",
    "Local Cat Achieves Lifelong Dream Of Knocking Glass Off Table",
    "Nation's Grandmothers Announce Joint Venture To Finally Fix The Internet",
    "Time Zone Confusion Leads To Man Attending Yesterday's Meeting Tomorrow",
    "International Summit Delayed After World Leaders Cannot Agree On Lunch Order",
    "Small Country Accidentally Becomes World Power After Filling Out Wrong Form",
    "Tourist Disappointed To Learn Famous Landmark Looks Exactly Like Photos",
    "Antarctica Releases Statement Asking Everyone To Please Stop Visiting",
    "Global Supply Chain Issues Traced Back To One Guy Named Dave",
    // Health
    "Study: Running Late For Appointment Burns More Calories Than Actual Exercise",
    "Doctors Recommend 8 Hours Of Sleep But Only Between 2AM And 4AM Apparently",
    "New Superfood Discovered That Tastes Like Sadness But Cures Everything",
    "Fitness Tracker Passive-Aggressively Reminds User They Haven't Moved In 6 Hours",
    "Man Claims He Can Sleep Anywhere, Proves It During Important Presentation",
    "Hospital Installs Revolving Door For Patients Who Google Their Symptoms",
    // Crypto / Web3
    "DAO Votes To Form Committee To Discuss Whether Committees Are Decentralized Enough",
    "NFT Of This Headline Currently On Sale For 0.001 ETH",
    "Crypto Bro Explains Blockchain At Party, Somehow Still Has No Friends",
    "Smart Contract Found To Be Neither Smart Nor A Contract",
    "Man Loses Fortune In Crypto, Gains Fortune In Life Lessons He Will Not Apply",
    "Decentralized Organization Discovers They Need Someone In Charge After All",
    "Web3 Startup Disrupting The Revolutionary Industry Of Sending Money To People",
    "Token Launch Delayed Because Founders Can't Agree On Which Animal For The Logo",
    // Entertainment
    "Movie Sequel Nobody Asked For Outperforms Original Nobody Remembers",
    "Streaming Service Cancels Show After Viewers Finish It Too Quickly",
    "Band's Reunion Tour Canceled After Members Remember Why They Broke Up",
    "Award Show Runs Out Of Awards, Starts Giving Out Participation Trophies",
    "Director's Cut Of Film Adds 4 Hours Of Director Explaining Why Film Is Good",
    // Climate
    "Weather Forecast Gives Up, Just Says 'Weird' For Next Seven Days",
    "Polar Bear Writes Strongly-Worded Letter To Oil Companies",
    "Last Glacier Requests Transfer To Colder Planet",
    "Electric Car Owner Smugly Charges Vehicle Using Electricity From Coal Plant",
    // Sports
    "Referee Makes Correct Call, Fans Outraged",
    "Athlete Credits Success To Hard Work And That One Weird Supplement Nobody's Heard Of",
    "Fantasy Football Expert Exposed As Just A Guy Who Flips A Coin",
    "Olympic Committee Adds 'Scrolling Through Phone' As Official Sport",
];

const TOPIC_SETS: &[&[&str]] = &[
    &["satire", "technology"],
    &["satire", "politics"],
    &["satire", "science"],
    &["satire", "business"],
    &["satire", "world"],
    &["satire", "health"],
    &["satire", "entertainment"],
    &["satire", "climate"],
    &["satire", "sports"],
];

const REGIONS: &[Option<&str>] = &[
    Some("africa"),
    Some("asia"),
    Some("europe"),
    Some("middle-east"),
    Some("latin-america"),
    Some("north-america"),
    Some("oceania"),
    None,
];

const BODIES: &[&str] = &[
    "In a development that surprised absolutely no one, experts confirmed what everyone already suspected. \
     Sources close to the matter described the situation as 'predictable yet somehow still disappointing.' \
     At press time, a follow-up committee had been formed to investigate why the first committee took so long.",
    "Witnesses report the incident unfolded exactly as pessimists had predicted, vindicating years of \
     cynical commentary. 'We tried to warn them,' said a spokesperson who declined to be named, \
     'but they were too busy attending a mandatory fun workshop.' The situation is expected to resolve \
     itself sometime between next quarter and the heat death of the universe.",
    "Industry analysts are calling it 'a paradigm shift,' which is analyst-speak for 'we have no idea \
     what's happening either.' The announcement sent shockwaves through approximately three people, \
     all of whom were already on their way to lunch. A formal response is expected once leadership \
     returns from an offsite retreat themed 'Embracing Change While Changing Nothing.'",
    "The revelation has prompted calls for urgent action, which insiders say will be scheduled for \
     the next fiscal year at the earliest. Meanwhile, stakeholders have expressed a range of emotions \
     from mild concern to aggressive indifference. 'We remain cautiously optimistic,' said a \
     representative, reading directly from a template last updated in 2019.",
    "Early reports suggest the impact could be significant, though experts disagree on whether \
     'significant' means 'world-changing' or 'mildly inconvenient.' A hastily assembled task force \
     has been charged with producing a report that will, in all likelihood, recommend forming \
     another task force. The public is advised to remain calm and check back in six to eight weeks.",
];

#[cfg(test)]
fn generate_article(rng: &mut impl rand::Rng) -> Article {
    let title = *HEADLINES.choose(rng).expect("headlines not empty");
    generate_article_with_title(rng, title)
}

fn generate_article_with_title(rng: &mut impl rand::Rng, title: &str) -> Article {
    let id = ulid::Ulid::new().to_string();
    let url = format!("https://demo.tremolo.news/{id}");
    let url_hash = hex::encode(Sha256::digest(format!("demo:{id}").as_bytes()));

    let title = title.to_string();
    let body = (*BODIES.choose(rng).expect("bodies not empty")).to_string();
    let topics = TOPIC_SETS
        .choose(rng)
        .expect("topic sets not empty")
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    let region = REGIONS.choose(rng).expect("regions not empty").map(String::from);

    Article {
        id,
        source_id: SOURCE_ID.to_string(),
        title,
        body: Some(body),
        body_type: "summary".to_string(),
        url,
        url_hash,
        topics,
        region,
        published_at: Utc::now(),
        ingested_at: Utc::now(),
    }
}

pub async fn run(
    pool: PgPool,
    metrics: Arc<Metrics>,
    mut shutdown: watch::Receiver<()>,
) -> Result<(), Box<dyn std::error::Error>> {
    tracing::info!("demo fake-news generator started (interval=60s)");
    let mut interval = tokio::time::interval(INTERVAL);
    let mut rng = rand::rngs::StdRng::from_rng(&mut rand::rng());

    // Shuffle headlines and cycle through them in order.
    // Each new article replaces the previous one (by tracked ID).
    let mut order: Vec<usize> = (0..HEADLINES.len()).collect();
    order.shuffle(&mut rng);
    let mut cursor = 0;
    let mut prev_id: Option<String> = None;

    loop {
        tokio::select! {
            _ = interval.tick() => {}
            _ = shutdown.changed() => {
                tracing::info!("demo generator shutting down");
                return Ok(());
            }
        }

        // Delete the previous demo article to keep a 1-in 1-out rotation.
        if let Some(ref old_id) = prev_id
            && let Err(e) = tremolo_core::queries::delete_article_by_id(&pool, old_id).await
        {
            tracing::warn!(error = %e, "failed to delete previous demo article");
        }

        // Pick the next headline from the shuffled order; reshuffle when exhausted.
        if cursor >= order.len() {
            order.shuffle(&mut rng);
            cursor = 0;
        }
        let article = generate_article_with_title(&mut rng, HEADLINES[order[cursor]]);
        cursor += 1;

        match tremolo_core::queries::insert_article(&pool, &article).await {
            Ok(true) => {
                tracing::info!(title = %article.title, "demo headline inserted");
                metrics.articles_ingested.fetch_add(1, Ordering::Relaxed);
                prev_id = Some(article.id);
            }
            Ok(false) => tracing::warn!("demo article deduplicated (should not happen)"),
            Err(e) => tracing::error!(error = %e, "failed to insert demo article"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_articles_have_unique_hashes() {
        let mut rng = rand::rngs::StdRng::from_rng(&mut rand::rng());
        let a1 = generate_article(&mut rng);
        let a2 = generate_article(&mut rng);
        assert_ne!(a1.url_hash, a2.url_hash);
        assert_ne!(a1.id, a2.id);
    }

    #[test]
    fn generated_articles_have_valid_fields() {
        let mut rng = rand::rngs::StdRng::from_rng(&mut rand::rng());
        let article = generate_article(&mut rng);
        assert_eq!(article.source_id, SOURCE_ID);
        assert!(!article.title.is_empty());
        assert!(article.topics.contains(&"satire".to_string()));
        assert!(article.url.starts_with("https://demo.tremolo.news/"));
        assert_eq!(article.body_type, "summary");
    }

    #[test]
    fn all_headlines_are_non_empty() {
        for headline in HEADLINES {
            assert!(!headline.is_empty());
        }
    }

    #[test]
    fn headline_count_is_sufficient() {
        assert!(HEADLINES.len() >= 80, "expected at least 80 headlines, got {}", HEADLINES.len());
    }
}
