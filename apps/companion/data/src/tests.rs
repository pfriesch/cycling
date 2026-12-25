use super::link::tests::device;
use super::shapes::{ContractValue, Fit, Joined, Network, Outcome as Done, Ride, Rides, Today, Wifi};
use super::state::{Link, Peer};
use super::{Tornante, BOND};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use exact_runner::{Answer, DataError, DataSource, Outcome, Response, Store, Value};
use serde_json::{json, Value as Json};

const NOW_MS: u64 = 1_795_500_720_000;

fn module_reply(v: Json) -> Outcome {
    Outcome::Response(Response { status: 200, headers: Vec::new(), body: v.to_string().into_bytes() })
}

/// One request the device heard, read back: method, path, body, and when the phone sent it.
fn heard(plain: &[u8], native: &Json) -> Json {
    let text = String::from_utf8_lossy(plain);
    let (head, body) = text.split_once("\r\n\r\n").unwrap();
    let mut line = head.lines().next().unwrap().split(' ');
    json!({ "method": line.next(), "path": line.next(), "body": body, "after_ms": native["after_ms"] })
}

struct Bench {
    tornante: Tornante,
    store: Store,
    heard: Vec<Json>,
    natives: Vec<Json>,
    saved: Option<Json>,
}

impl Bench {
    fn kept(word: Option<&str>) -> Bench {
        let secrets = word.map(|w| (BOND.to_string(), w.as_bytes().to_vec()));
        let store = Store::new(Tornante::default().grants(), secrets);
        // One the Swift module has answered: sync_tests drives a new one.
        let tornante = Tornante { heard: true, ..Tornante::default() };
        Bench { tornante, store, heard: Vec::new(), natives: Vec::new(), saved: None }
    }

    fn bonded() -> Bench {
        Bench::kept(Some("bonded"))
    }

    fn connected() -> Bench {
        let mut bench = Bench::bonded();
        bench.tornante.companion.link = Link::Connected(Peer { channel: Some(1), ..Peer::default() });
        bench
    }

    /// What the Swift module does with one request: `reply` is the device's HTTP response.
    fn swift(&mut self, request: &Json, reply: &str) -> Outcome {
        self.natives.push(request.clone());
        match request["op"].as_str().unwrap() {
            "exchange" => {
                let send = B64.decode(request["send"].as_str().unwrap()).unwrap();
                let mut plain = Vec::new();
                let frames = device(&send, |p| {
                    plain = p.to_vec();
                    reply.as_bytes().to_vec()
                });
                self.heard.push(heard(&plain, request));
                module_reply(json!({ "frames": B64.encode(frames), "unix_ms": NOW_MS }))
            }
            "open" if !self.tornante.companion.link.ready() => {
                Outcome::Response(Response { status: 500, headers: Vec::new(), body: b"not connected".to_vec() })
            }
            "fetchCatalog" => {
                let text = if request["url"].as_str().unwrap_or("").contains("bad") {
                    "not json"
                } else {
                    r#"{"regions":[{"name":"Test Region","detail":"10 MB","url":"https://maps.example/test.terrain"}]}"#
                };
                module_reply(json!({ "text": text }))
            }
            "downloadMap" => module_reply(json!({ "path": "doc:/downloaded.terrain" })),
            "testNotification" => module_reply(json!({})),
            "notifications" | "notificationSettings" => module_reply(json!({ "decision": "allow" })),
            "strava" if request["act"] == "get" => {
                let path = request["path"].as_str().unwrap();
                let text = match path.split('?').next().unwrap() {
                    "/segments/starred" => r#"[{"id":7,"name":"Hill","activity_type":"Ride","athlete_pr_effort":{"pr_elapsed_time":150}},{"id":8,"name":"Gone","activity_type":"Ride"}]"#,
                    "/segments/7/streams" => r#"{"latlng":{"data":[[48.0,11.0],[48.004,11.0]]},"distance":{"data":[0.0,444.8]},"altitude":{"data":[500.0,520.0]}}"#,
                    "/segment_efforts" if path.contains("segment_id=7") => r#"[{"id":70,"elapsed_time":170},{"id":71,"elapsed_time":150}]"#,
                    "/segment_efforts/71/streams" => r#"{"time":{"data":[0,150]},"distance":{"data":[0.0,445.0]}}"#,
                    // The second segment is gone: Strava has no line of it.
                    _ => "null",
                };
                module_reply(json!({ "text": text }))
            }
            "strava" => module_reply(json!({ "connected": request["act"] != "forget" })),
            "events" | "close" => module_reply(json!({ "events": [] })),
            op => panic!("unexpected op {op}"),
        }
    }

    /// Answer `source`, playing one device reply per HTTP request, until it answers now.
    fn run(&mut self, source: &str, args: &[Value], replies: &[&str]) -> Result<Answer, DataError> {
        let mut answer = self.tornante.answer(&mut self.store, source, args);
        let mut replies = replies.iter();
        loop {
            let Ok(Answer::Later(request)) = &answer else {
                return answer;
            };
            let outcome = match &request.storage {
                Some(payload) => {
                    self.saved = Some(serde_json::from_slice(payload).unwrap());
                    Outcome::Storage(b"null".to_vec())
                }
                None => {
                    let native: Json = serde_json::from_slice(&request.body).unwrap();
                    let reply = if native["op"] == "exchange" { replies.next().expect("a reply for each request") } else { &"" };
                    self.swift(&native, reply)
                }
            };
            answer = self.tornante.parse(&mut self.store, source, args, outcome);
        }
    }
}

fn ask(source: &str, args: &[Value], raw: &str) -> Result<Answer, DataError> {
    Bench::connected().run(source, args, &[raw])
}

/// Drive one Wi-Fi write through the device's replies; the requests it sent and its answer.
fn fly(source: &str, args: &[Value], replies: &[String]) -> (Vec<Json>, Result<Answer, DataError>) {
    let mut bench = Bench::connected();
    let replies: Vec<&str> = replies.iter().map(String::as_str).collect();
    let answer = bench.run(source, args, &replies);
    (bench.heard, answer)
}

#[test]
fn climb_plans_use_the_device_api() {
    let mut bench = Bench::connected();
    let args = [
        Value::str("Summit"),
        Value::str("480000000"),
        Value::str("115000000"),
        Value::str("4200"),
        Value::str("640"),
        Value::str("5"),
    ];
    let answer = bench.run("saveClimb", &args, &["HTTP/1.1 204 No Content\r\n\r\n"]);
    assert!(matches!(answer, Ok(Answer::Now(_))), "{answer:?}");
    assert_eq!(
        bench.heard[0]["path"],
        "/api/climbs?name=Summit&lat_e7=480000000&lon_e7=115000000&length_m=4200&gain_m=640&category=5"
    );
    let answer = bench.run(
        "useClimb",
        &[Value::Number(3.0)],
        &["HTTP/1.1 204 No Content\r\n\r\n"],
    );
    assert!(matches!(answer, Ok(Answer::Now(_))), "{answer:?}");
    assert_eq!(bench.heard[1]["method"], "POST");
    assert_eq!(bench.heard[1]["path"], "/api/climbs/route?index=3");
    let answer = bench.run(
        "deleteClimb",
        &[Value::Number(3.0)],
        &["HTTP/1.1 204 No Content\r\n\r\n"],
    );
    assert!(matches!(answer, Ok(Answer::Now(_))), "{answer:?}");
    assert_eq!(bench.heard[2]["method"], "DELETE");
    assert_eq!(bench.heard[2]["path"], "/api/climbs?index=3");
}

#[test]
fn starred_segments_replace_the_ones_on_the_bike_computer() {
    const DONE: &str = "HTTP/1.1 204 No Content\r\n\r\n";
    let mut bench = Bench::connected();
    let answer = bench.run("syncSegments", &[], &[DONE, DONE]);
    assert!(matches!(answer, Ok(Answer::Now(_))), "{answer:?}");
    let heard: Vec<(&str, &str)> =
        bench.heard.iter().map(|h| (h["method"].as_str().unwrap(), h["path"].as_str().unwrap())).collect();
    assert_eq!(heard, [("DELETE", "/api/segments"), ("PUT", "/api/segments")]);
}

#[test]
fn a_bike_computer_without_segments_asks_for_an_update() {
    let answer = Bench::connected().run("syncSegments", &[], &["HTTP/1.1 404 Not Found\r\n\r\n"]);
    assert!(matches!(&answer, Err(DataError::Unavailable(why)) if why.contains("Update")), "{answer:?}");
}

#[test]
fn segments_show_the_time_to_beat() {
    let raw = ok(r#"{"max":12,"segments":[{"id":"7","name":"HILL","best_s":151},{"id":"8","name":"NEW","best_s":0}]}"#);
    let mut bench = Bench::connected();
    let Ok(Answer::Now(value)) = bench.run("segments", &[], &[&raw]) else { panic!("no segments") };
    let shown = format!("{value:?}");
    assert!(shown.contains("PR 2:31") && shown.contains("No time yet"), "{shown}");
}

#[test]
fn saved_places_use_the_device_api() {
    let mut bench = Bench::connected();
    let args = [
        Value::str("Fountain"),
        Value::str("480000000"),
        Value::str("115000000"),
        Value::str("water"),
    ];
    let answer = bench.run("savePlace", &args, &["HTTP/1.1 204 No Content\r\n\r\n"]);
    assert!(matches!(answer, Ok(Answer::Now(_))), "{answer:?}");
    assert_eq!(
        bench.heard[0]["path"],
        "/api/places?name=Fountain&lat_e7=480000000&lon_e7=115000000&kind=water"
    );
    let answer = bench.run(
        "usePlace",
        &[Value::Number(2.0)],
        &["HTTP/1.1 204 No Content\r\n\r\n"],
    );
    assert!(matches!(answer, Ok(Answer::Now(_))), "{answer:?}");
    assert_eq!(bench.heard[1]["method"], "POST");
    assert_eq!(bench.heard[1]["path"], "/api/places/route?index=2");
    let answer = bench.run(
        "deletePlace",
        &[Value::Number(2.0)],
        &["HTTP/1.1 204 No Content\r\n\r\n"],
    );
    assert!(matches!(answer, Ok(Answer::Now(_))), "{answer:?}");
    assert_eq!(bench.heard[2]["method"], "DELETE");
    assert_eq!(bench.heard[2]["path"], "/api/places?index=2");
}

#[test]
fn a_reply_that_does_not_frame_drops_the_channel_and_the_link_stays() {
    let mut bench = Bench::connected();
    bench.tornante.answer(&mut bench.store, "today", &[]).unwrap();
    let cut = module_reply(json!({ "frames": B64.encode([5, 0, b'H']) }));
    assert_eq!(bench.tornante.parse(&mut bench.store, "today", &[], cut), Err(DataError::Unavailable("the bike computer sent half a frame".into())));
    assert!(bench.tornante.companion.link.peer().is_some(), "the peripheral stays connected");
    assert_eq!(
        bench.tornante.answer(&mut bench.store, "wifi", &[]),
        Err(DataError::Unavailable("Not connected to the bike computer".into())),
        "the channel out of step is not used again"
    );
}

#[test]
fn a_join_without_a_channel_never_sends_the_password() {
    let mut bench = Bench::bonded();
    let answer = bench.tornante.answer(&mut bench.store, "join", &join_args());
    assert_eq!(answer, Err(DataError::Unavailable("Not connected to the bike computer".into())));
    assert!(bench.natives.is_empty());
}

#[test]
fn find_makes_the_bike_computer_beep_or_says_why_not() {
    let mut bench = Bench::connected();
    let Ok(Answer::Now(_)) = bench.run("find", &[], &["HTTP/1.1 204 No Content\r\n\r\n"]) else { panic!() };
    assert_eq!(bench.heard, [json!({ "method": "POST", "path": "/api/find", "body": "", "after_ms": 0 })]);
    let riding = "HTTP/1.1 409 Conflict\r\nContent-Length: 18\r\n\r\n{\"error\":\"riding\"}";
    assert_eq!(ask("find", &[], riding), Err(DataError::Unavailable("It is on a ride. Try again when it stands still.".into())));
}

#[test]
fn forget_asks_the_bike_computer_to_drop_the_bond_then_the_module_forgets_it() {
    let mut bench = Bench::connected();
    let Ok(Answer::Now(v)) = bench.run("unpair", &[], &["HTTP/1.1 204 No Content\r\n\r\n"]) else { panic!() };
    assert_eq!(bench.heard, [json!({ "method": "DELETE", "path": "/api/phone", "body": "", "after_ms": 0 })]);
    assert_eq!(bench.natives.last().unwrap(), &json!({ "op": "events", "do": ["rest"] }));
    let view = bench.tornante.view();
    assert_eq!(v, view.to_value());
    assert!(!view.paired && view.again && !view.failed, "the rider forgets Tornante in Settings too");
    assert_eq!(bench.store.get(BOND), Some("forgot"));
}

#[test]
fn forget_away_from_the_bike_computer_still_forgets_it_here() {
    let mut bench = Bench::bonded();
    bench.tornante.companion.link = Link::Connected(Peer::default());
    let Ok(Answer::Now(_)) = bench.run("unpair", &[], &[]) else { panic!() };
    assert!(bench.heard.is_empty());
    let ops: Vec<&Json> = bench.natives.iter().map(|n| &n["op"]).collect();
    assert_eq!(ops, ["open", "events"]);
    assert_eq!(bench.natives[1]["do"], json!(["rest"]), "this iPhone lets go all the same");
    assert_eq!(bench.store.get(BOND), Some("kept"));
    let view = bench.tornante.view();
    assert_eq!((view.line.as_str(), view.failed), ("The bike computer was not reached and still knows this iPhone. On it, open Phone and tap Forget.", true));
}

#[test]
fn pair_again_looks_once_more_and_clears_the_refusal() {
    let mut bench = Bench::kept(Some("refused"));
    let Ok(Answer::Now(v)) = bench.run("look", &[], &[]) else { panic!() };
    assert_eq!(bench.natives, [json!({ "op": "events", "do": ["look"] })]);
    assert_eq!(v, bench.tornante.view().to_value());
    assert!(!bench.tornante.view().again);
    assert_eq!(bench.store.get(BOND), None, "a launch starts unpaired until iOS bonds");
}

#[test]
fn a_ride_downloads_to_a_file_for_the_share_sheet() {
    let args = [Value::str("f12-17"), Value::str("tornante-2026-11-24-0712-ride17.fit")];
    let fit: Vec<u8> = (0..3000u32).map(|i| (i % 251) as u8).collect();
    let response =
        [format!("HTTP/1.1 200 OK\r\nContent-Type: application/vnd.ant.fit\r\nContent-Length: {}\r\n\r\n", fit.len()).as_bytes(), &fit]
            .concat();
    let mut bench = Bench::connected();
    let Ok(Answer::Later(request)) = bench.tornante.answer(&mut bench.store, "fit", &args) else { panic!() };
    let native: Json = serde_json::from_slice(&request.body).unwrap();
    assert_eq!(native["timeout_ms"], 120_000);
    let send = B64.decode(native["send"].as_str().unwrap()).unwrap();
    let frames = device(&send, |_| response.clone());
    let reply = module_reply(json!({ "frames": B64.encode(frames) }));
    let Ok(Answer::Later(write)) = bench.tornante.parse(&mut bench.store, "fit", &args, reply) else { panic!() };
    let write: Json = serde_json::from_slice(write.storage.as_ref().unwrap()).unwrap();
    assert_eq!(write["op"], "fs.writeFile");
    assert_eq!(write["args"]["path"], "app:/cache/tornante-2026-11-24-0712-ride17.fit");
    assert_eq!(serde_json::from_value::<Vec<u8>>(write["args"]["bytes"].clone()).unwrap(), fit);
    let want = Fit { path: "app:/cache/tornante-2026-11-24-0712-ride17.fit".into() };
    assert_eq!(bench.tornante.parse(&mut bench.store, "fit", &args, Outcome::Storage(b"null".to_vec())), Ok(Answer::Now(want.to_value())));
}

#[test]
fn a_short_download_is_not_saved() {
    let args = [Value::str("f12-17"), Value::str("ride.fit")];
    let short = "HTTP/1.1 200 OK\r\nContent-Length: 1048\r\n\r\nFIT";
    assert_eq!(Bench::connected().run("fit", &args, &[short]), Err(DataError::Unavailable("the download was cut short".into())));
}

fn ok(json: &str) -> String {
    format!("HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{json}", json.len())
}

#[test]
fn rides_are_dated_in_the_phones_zone_newest_first() {
    // The activity list streams with no Content-Length: the zero frame ends it.
    let raw = "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: application/json\r\nCache-Control: no-store\r\n\r\n".to_string()
        + r#"{"indexing":false,"activities":[{"id":"f12-17","ride":17,"medium":"files","start":1795500720,"duration_s":6130,"distance_m":48312,"samples":6130,"gps":true,"power":true,"heart":false,"end":"stopped","unsaved":false},{"id":"i0-16","ride":16,"medium":"internal","start":null,"duration_s":905,"distance_m":null,"samples":905,"gps":false,"power":false,"heart":true,"end":"open","unsaved":true}]}"#;
    let rides = Rides {
        indexing: false,
        rides: vec![
            Ride {
                id: "f12-17".into(),
                title: "Tue 24 Nov, 07:12".into(),
                subtitle: "1:42:10 · 48.3 km".into(),
                power: true,
                heart: false,
                date: "Tue 24 Nov 2026".into(),
                start: "07:12".into(),
                moving: "1:42:10".into(),
                distance: "48.3 km".into(),
                speed: "28.4 km/h".into(),
                recorded: "GPS, Power".into(),
                file: "tornante-2026-11-24-0712-ride17.fit".into(),
            },
            Ride {
                id: "i0-16".into(),
                title: "Ride 16".into(),
                subtitle: "15:05".into(),
                power: false,
                heart: true,
                date: "Unknown".into(),
                start: "Unknown".into(),
                moving: "15:05".into(),
                distance: "Not recorded".into(),
                speed: "Not recorded".into(),
                recorded: "Heart rate".into(),
                file: "tornante-ride16.fit".into(),
            },
        ],
    };
    // 1795500720 is 2026-11-24 06:12 UTC; the phone is an hour east (CET).
    assert_eq!(ask("rides", &[Value::Number(60.0)], &raw), Ok(Answer::Now(rides.to_value())));
}

#[test]
fn a_ride_across_midnight_in_utc_takes_the_local_day() {
    let raw = ok(
        r#"{"indexing":true,"activities":[{"id":"f1-2","ride":2,"medium":"files","start":1795558800,"duration_s":59,"distance_m":0,"samples":59,"gps":false,"power":false,"heart":false,"end":"stopped","unsaved":false}]}"#,
    );
    let Ok(Answer::Now(v)) = ask("rides", &[Value::Number(-300.0)], &raw) else { panic!() };
    // 2026-11-24 22:20 UTC is 17:20 five hours west.
    let ride = Ride {
        id: "f1-2".into(),
        title: "Tue 24 Nov, 17:20".into(),
        subtitle: "0:59 · 0.0 km".into(),
        power: false,
        heart: false,
        date: "Tue 24 Nov 2026".into(),
        start: "17:20".into(),
        moving: "0:59".into(),
        distance: "0.0 km".into(),
        speed: "0.0 km/h".into(),
        recorded: "Time only".into(),
        file: "tornante-2026-11-24-1720-ride2.fit".into(),
    };
    assert_eq!(v, Rides { indexing: true, rides: vec![ride] }.to_value());
}

#[test]
fn todays_workout_or_none() {
    let planned = ok(r#"{"store":"ok","workout":{"name":"Sweet \"spot\" 3x12","minutes":45,"steps":12}}"#);
    let want = Today { planned: true, name: "Sweet \"spot\" 3x12".into(), detail: "45 min · 12 steps".into() };
    assert_eq!(ask("today", &[], &planned), Ok(Answer::Now(want.to_value())));

    let none = ok(r#"{"store":"ok","workout":null}"#);
    let want = Today { planned: false, name: "No workout today".into(), detail: String::new() };
    assert_eq!(ask("today", &[], &none), Ok(Answer::Now(want.to_value())));
}

#[test]
fn a_refusal_or_broken_reply_fails_the_resource() {
    let refused = "HTTP/1.1 503 Service Unavailable\r\nConnection: close\r\nContent-Length: 20\r\n\r\n{\"error\":\"indexing\"}";
    assert_eq!(ask("rides", &[Value::Number(0.0)], refused), Err(DataError::Unavailable("the bike computer answered 503".into())));
    assert!(matches!(ask("today", &[], "HTTP/1.1 200 OK\r\n"), Err(DataError::Unavailable(_))));
    assert!(matches!(ask("today", &[], &ok(r#"{"store":"io","workout":null}"#)), Err(DataError::Unavailable(_))));
    let mut bench = Bench::connected();
    bench.tornante.answer(&mut bench.store, "today", &[]).unwrap();
    let channel_closed = Outcome::Response(Response { status: 500, headers: Vec::new(), body: b"channel closed".to_vec() });
    assert_eq!(bench.tornante.parse(&mut bench.store, "today", &[], channel_closed), Err(DataError::Unavailable("channel closed".into())));
}

#[test]
fn average_speed_is_distance_over_moving_time() {
    assert_eq!(super::device::average_speed(Some(36_000), 3600), Some("36.0 km/h".into()));
    assert_eq!(super::device::average_speed(Some(48_312), 6130), Some("28.4 km/h".into()));
    assert_eq!(super::device::average_speed(None, 3600), None);
    assert_eq!(super::device::average_speed(Some(100), 0), None);
}

const STATION: &str = r#"{"configured":"home","state":"connected","online":true,"rssi":-58,"op":{"seq":7,"pending":false,"error":null},"networks":[{"ssid":"home","rssi":-58,"secure":true},{"ssid":"Neighbour 5G","rssi":-67,"secure":true},{"ssid":"Cafe","rssi":-81,"secure":false}]}"#;

#[test]
fn wifi_shows_the_current_network_and_the_scan() {
    let want = Wifi {
        configured: true,
        ssid: "home".into(),
        state: "Connected".into(),
        ink: "tornante.green".into(),
        bars: 3.0,
        signal: "Strong signal".into(),
        networks: vec![
            Network { ssid: "home".into(), secure: true, bars: 3.0, signal: "Strong signal".into(), joined: true },
            Network { ssid: "Neighbour 5G".into(), secure: true, bars: 2.0, signal: "Fair signal".into(), joined: false },
            Network { ssid: "Cafe".into(), secure: false, bars: 1.0, signal: "Weak signal".into(), joined: false },
        ],
    };
    assert_eq!(ask("wifi", &[], &ok(STATION)), Ok(Answer::Now(want.to_value())));
}

#[test]
fn wifi_with_nothing_saved_is_not_set_up() {
    let body = r#"{"configured":null,"state":"off","online":false,"rssi":null,"op":{"seq":0,"pending":false,"error":null},"networks":[]}"#;
    let Ok(Answer::Now(v)) = ask("wifi", &[], &ok(body)) else { panic!() };
    let want = Wifi {
        configured: false,
        ssid: String::new(),
        state: "Not Set Up".into(),
        ink: "-exact-secondary-label".into(),
        bars: 0.0,
        signal: String::new(),
        networks: vec![],
    };
    assert_eq!(v, want.to_value());
}

#[test]
fn state_labels_and_signal_bars() {
    use super::wifi::{bars, state_label};
    let labels: Vec<_> = ["connected", "joining", "no_internet", "off", "failed", "idle"].map(state_label).into();
    assert_eq!(labels, ["Connected", "Joining…", "No Internet", "Not Set Up", "Failed", "Not Connected"]);
    assert_eq!([-40, -60, -61, -70, -71, -90].map(bars), [3, 3, 2, 2, 1, 1]);
}

fn accepted(seq: u32) -> String {
    let body = format!(r#"{{"seq":{seq}}}"#);
    format!("HTTP/1.1 202 Accepted\r\nContent-Length: {}\r\n\r\n{body}", body.len())
}

fn station(state: &str, seq: u32, pending: bool, error: Option<&str>) -> String {
    let error = error.map_or("null".into(), |e| format!("\"{e}\""));
    ok(&format!(
        r#"{{"configured":"home","state":"{state}","online":false,"rssi":-60,"op":{{"seq":{seq},"pending":{pending},"error":{error}}},"networks":[]}}"#
    ))
}

const BUSY: &str = "HTTP/1.1 409 Conflict\r\nContent-Length: 16\r\n\r\n{\"error\":\"busy\"}";

fn join_args() -> [Value; 2] {
    [Value::str("home"), Value::str("correct horse")]
}

#[test]
fn a_join_puts_the_network_then_polls_until_the_station_settles() {
    let replies = [accepted(8), station("joining", 8, true, None), station("connected", 8, false, None)];
    let (requests, answer) = fly("join", &join_args(), &replies);
    assert_eq!(requests[0]["method"], "PUT");
    assert_eq!(requests[0]["path"], "/api/wifi");
    assert_eq!(requests[0]["body"], r#"{"password":"correct horse","ssid":"home"}"#);
    assert!(requests[1..].iter().all(|r| r["method"] == "GET" && r["path"] == "/api/wifi" && r["after_ms"] == 1000));
    let want = Joined { outcome: "joined".into(), ssid: "home".into(), text: String::new() };
    assert_eq!(answer, Ok(Answer::Now(want.to_value())));
}

#[test]
fn a_join_reads_only_its_own_operation() {
    // The station still reports the scan before it (seq 7) as settled.
    let replies = [accepted(8), station("connected", 7, false, None), station("no_internet", 8, false, None)];
    let (_, answer) = fly("join", &join_args(), &replies);
    let want = Joined { outcome: "no_internet".into(), ssid: "home".into(), text: "Joined, no internet".into() };
    assert_eq!(answer, Ok(Answer::Now(want.to_value())));
}

#[test]
fn a_wrong_password_and_a_missing_network() {
    let (_, answer) = fly("join", &join_args(), &[accepted(3), station("failed", 3, false, Some("wrong_password"))]);
    let want = Joined { outcome: "wrong_password".into(), ssid: "home".into(), text: String::new() };
    assert_eq!(answer, Ok(Answer::Now(want.to_value())));
    let (_, answer) = fly("join", &join_args(), &[accepted(3), station("failed", 3, false, Some("network_not_found"))]);
    let want = Joined { outcome: "failed".into(), ssid: "home".into(), text: "The bike computer cannot find “home”.".into() };
    assert_eq!(answer, Ok(Answer::Now(want.to_value())));
}

#[test]
fn a_busy_device_is_retried_once() {
    let (requests, answer) = fly("join", &join_args(), &[BUSY.into(), accepted(4), station("connected", 4, false, None)]);
    assert_eq!(requests[1]["method"], "PUT");
    assert_eq!(requests[1]["after_ms"], 1500);
    assert!(matches!(answer, Ok(Answer::Now(_))));
    let (_, answer) = fly("join", &join_args(), &[BUSY.into(), BUSY.into()]);
    let want = Joined { outcome: "failed".into(), ssid: "home".into(), text: "Bike computer is busy".into() };
    assert_eq!(answer, Ok(Answer::Now(want.to_value())));
}

#[test]
fn a_join_gives_up_after_30_seconds() {
    let mut replies = vec![accepted(5)];
    replies.extend(std::iter::repeat_n(station("joining", 5, true, None), 31));
    let (requests, answer) = fly("join", &join_args(), &replies);
    assert_eq!(requests.len(), 32, "the PUT and a poll a second for 31 s");
    let want =
        Joined {
            outcome: "failed".into(), ssid: "home".into(), text: "The bike computer did not join “home” within 30 seconds.".into()
        };
    assert_eq!(answer, Ok(Answer::Now(want.to_value())));
}

#[test]
fn a_refused_password_says_why() {
    let refused = "HTTP/1.1 400 Bad Request\r\nContent-Length: 20\r\n\r\n{\"error\":\"password\"}";
    let (_, answer) = fly("join", &join_args(), &[refused.into()]);
    let want = Joined { outcome: "failed".into(), ssid: "home".into(), text: "The password must be 8 to 63 characters.".into() };
    assert_eq!(answer, Ok(Answer::Now(want.to_value())));
}

#[test]
fn a_scan_and_a_forget_finish_when_their_operation_does() {
    let (requests, answer) = fly("scan", &[], &[accepted(9), station("connected", 9, true, None), station("connected", 9, false, None)]);
    assert_eq!((requests[0]["method"].as_str(), requests[0]["path"].as_str()), (Some("POST"), Some("/api/wifi/scan")));
    assert_eq!(answer, Ok(Answer::Now(Done { ok: true, text: String::new() }.to_value())));
    let (requests, answer) = fly("forget", &[], &[accepted(2), station("off", 2, false, None)]);
    assert_eq!((requests[0]["method"].as_str(), requests[0]["path"].as_str()), (Some("DELETE"), Some("/api/wifi")));
    assert_eq!(answer, Ok(Answer::Now(Done { ok: true, text: "Forgot the network".into() }.to_value())));
}

#[test]
fn requests_leave_in_the_order_they_were_made() {
    let mut bench = Bench::connected();
    for source in ["rides", "today", "wifi"] {
        let Ok(Answer::Later(request)) = bench.tornante.answer(&mut bench.store, source, &[]) else { panic!("{source}") };
        assert_eq!(request.http, exact_runner::HttpScheduling::Ordered, "{source}");
    }
}

#[test]
fn status_reads_the_bike_computers_identity_battery_and_storage() {
    let raw = ok(
        r#"{"device":"Tornante C606","firmware":"0.1.0","battery":86,"ftp":250,"lthr":160,"mode":"bluetooth","volatile":true,"indexing":false,"clear":null,"media":[{"medium":"internal","state":"ok","used_slots":3,"capacity_slots":64,"free_s":3600}]}"#,
    );
    let Ok(Answer::Now(v)) = ask("status", &[], &raw) else {
        panic!()
    };
    let want = crate::shapes::Status {
        device: "Tornante C606".into(),
        firmware: "0.1.0".into(),
        serial: "Not reported".into(),
        battery: 86.0,
        battery_text: "86%".into(),
        ftp: 250.0,
        lthr: 160.0,
        mode: "bluetooth".into(),
        volatile: true,
        indexing: false,
        clear: String::new(),
        media: vec![crate::shapes::Disk {
            name: "internal".into(),
            state: "ok".into(),
            used: 3.0,
            capacity: 64.0,
            free: "1:00:00".into(),
        }],
    };
    assert_eq!(v, want.to_value());
}

#[test]
fn course_shows_the_loaded_route() {
    let raw = ok(
        r#"{"store":"kept","loaded":true,"name":"Morning loop","points":128,"distance_m":48312}"#,
    );
    let Ok(Answer::Now(v)) = ask("course", &[], &raw) else {
        panic!()
    };
    let want = crate::shapes::Course {
        loaded: true,
        name: "Morning loop".into(),
        distance: "48.3 km".into(),
        points: 128.0,
        store: "kept".into(),
    };
    assert_eq!(v, want.to_value());
}

#[test]
fn the_profile_loads_empty_and_saves_a_rider() {
    let mut bench = Bench::kept(None);
    let Ok(Answer::Now(v)) = bench.run("profile", &[], &[]) else {
        panic!()
    };
    assert_eq!(
        v,
        crate::shapes::Profile {
            rider: Default::default(),
            bikes: Vec::new(),
            modes: Vec::new(),
            active_mode: String::new(),
        }
        .to_value()
    );
    let args = [
        Value::str("male"),
        Value::str("1990-05-10"),
        Value::str("180"),
        Value::str("70"),
        Value::str("190"),
        Value::str("250"),
        Value::str("160"),
    ];
    let Ok(Answer::Now(v)) = bench.run("saveRider", &args, &[]) else {
        panic!()
    };
    let saved = bench.saved.clone().unwrap();
    assert_eq!(saved["op"], "fs.atomicWriteFile");
    assert_eq!(
        bench.saved.unwrap()["args"]["path"],
        "app:/data/profile.json"
    );
    let want = crate::shapes::Profile {
        rider: crate::shapes::Rider {
            sex: "male".into(),
            birth: "1990-05-10".into(),
            height: 180.0,
            weight: 70.0,
            max_hr: 190.0,
            ftp: 250.0,
            lthr: 160.0,
        },
        bikes: Vec::new(),
        modes: Vec::new(),
        active_mode: String::new(),
    };
    assert_eq!(v, want.to_value());
}

#[test]
fn history_and_analysis_read_the_fit_files_on_the_phone() {
    use super::sync::{Manifest, RideEntry};
    let mut bench = Bench::kept(None);
    let mut manifest = Manifest::default();
    manifest.rides.insert(
        "ride2-1795500000".into(),
        RideEntry::Kept {
            id: "f1-2".into(),
            confirm: None,
            uploaded: false,
            retry: None,
        },
    );
    bench.tornante.record = super::Record::Read(manifest);
    bench.tornante.profile_loaded = true;
    bench.tornante.profile = Some(super::profile::Stored::default());
    bench.tornante.utc_offset_min = 60;
    let fit = crate::fit::Fit {
        t: (0..60).map(|i| i as f64).collect(),
        power: vec![200.0; 60],
        heart: vec![150.0; 60],
        dist: (0..60).map(|i| i as f64 / 10.0).collect(),
        start: Some(1_795_500_000),
        session_timer_s: Some(60.0),
        session_distance_km: Some(6.0),
        ..crate::track::tests::northward(60)
    };
    let rider = crate::fit::Rider::default();
    let one =
        crate::analytics::history_ride("f1-2".into(), "ride2-1795500000".into(), &fit, rider, 60);
    bench.tornante.fits.insert("ride2-1795500000".into(), Ok(fit));
    let Ok(Answer::Now(v)) = bench.run("history", &[], &[]) else {
        panic!()
    };
    assert_eq!(v, crate::analytics::history(vec![one.clone()]).to_value());
    let Ok(Answer::Now(detail)) = bench.run("analysis", &[Value::str("f1-2")], &[]) else {
        panic!()
    };
    let fit_again = crate::fit::Fit::default();
    let _ = fit_again;
    assert!(matches!(detail, Value::Record(_)));
    for (source, arg) in [("story", "f1-2"), ("exposure", "dark")] {
        let answer = bench.run(source, &[Value::str(arg)], &[]);
        assert!(matches!(answer, Ok(Answer::Now(Value::Record(_)))), "{source}");
    }
    // An error at once would refuse the tap that opens the page.
    for source in ["analysis", "story"] {
        let args = [Value::str("not-synced")];
        let first = bench.tornante.answer(&mut bench.store, source, &args);
        assert!(matches!(first, Ok(Answer::Later(_))), "{source} opens first");
        let Err(super::DataError::Unavailable(why)) = bench.run(source, &args, &[]) else {
            panic!()
        };
        assert!(why.starts_with("This ride is not on this iPhone yet."), "{why}");
    }
    let Ok(Answer::Now(stats)) = bench.run(
        "stats",
        &[Value::str("all"), Value::Number(1_795_500_720_000.0)],
        &[],
    ) else {
        panic!()
    };
    assert_eq!(
        stats,
        crate::analytics::stats("all", &[one], 1_795_500_720_000.0, 60).to_value()
    );
}

#[test]
fn a_gpx_file_is_read_from_the_picker_and_put_on_the_bike_computer() {
    let mut bench = Bench::connected();
    let args = [Value::str("doc:/1/route.gpx")];
    let gpx = "<gpx><trk><trkseg><trkpt lat=\"48.1\" lon=\"11.5\"/></trkseg></trk></gpx>";
    let Ok(Answer::Later(read)) = bench.tornante.answer(&mut bench.store, "loadCourse", &args) else {
        panic!()
    };
    let payload: Json =
        serde_json::from_slice(read.storage.as_ref().expect("a storage read")).unwrap();
    assert_eq!(payload["op"], "fs.readFile");
    assert_eq!(payload["args"]["path"], "doc:/1/route.gpx");
    let stored = Outcome::Storage(
        json!({ "base64": B64.encode(gpx) })
            .to_string()
            .into_bytes(),
    );
    let Ok(Answer::Later(exchange)) =
        bench
            .tornante
            .parse(&mut bench.store, "loadCourse", &args, stored)
    else {
        panic!()
    };
    let native: Json = serde_json::from_slice(&exchange.body).unwrap();
    assert_eq!(native["op"], "exchange");
    let reply = bench.swift(
        &native,
        &ok(r#"{"store":"kept","loaded":true,"name":"Route","points":2,"distance_m":100}"#),
    );
    let Ok(Answer::Later(clear)) =
        bench
            .tornante
            .parse(&mut bench.store, "loadCourse", &args, reply)
    else {
        panic!()
    };
    let native: Json = serde_json::from_slice(&clear.body).unwrap();
    assert_eq!(native["op"], "exchange");
    let reply = bench.swift(&native, "HTTP/1.1 204 No Content\r\n\r\n");
    let answer = bench
        .tornante
        .parse(&mut bench.store, "loadCourse", &args, reply);
    assert_eq!(
        answer,
        Ok(Answer::Now(
            Done {
                ok: true,
                text: "Route loaded".into()
            }
            .to_value()
        ))
    );
    assert_eq!(bench.heard[0]["method"], "PUT");
    assert_eq!(bench.heard[0]["path"], "/api/course");
    assert_eq!(bench.heard[0]["body"], gpx);
    assert_eq!(bench.heard[1]["method"], "DELETE");
    assert_eq!(bench.heard[1]["path"], "/api/climbs");
}

fn load_gpx(bench: &mut Bench, gpx: &str, replies: &[&str]) -> Result<Answer, DataError> {
    let args = [Value::str("doc:/1/route.gpx")];
    let Ok(Answer::Later(read)) = bench.tornante.answer(&mut bench.store, "loadCourse", &args) else {
        panic!()
    };
    assert!(read.storage.is_some(), "a storage read");
    let stored = Outcome::Storage(
        json!({ "base64": B64.encode(gpx) })
            .to_string()
            .into_bytes(),
    );
    let mut answer = bench
        .tornante
        .parse(&mut bench.store, "loadCourse", &args, stored);
    let mut replies = replies.iter();
    loop {
        let Ok(Answer::Later(request)) = &answer else {
            return answer;
        };
        let native: Json = serde_json::from_slice(&request.body).unwrap();
        assert_eq!(native["op"], "exchange");
        let reply = replies.next().expect("a reply for each request");
        let outcome = bench.swift(&native, reply);
        answer = bench
            .tornante
            .parse(&mut bench.store, "loadCourse", &args, outcome);
    }
}

#[test]
fn a_route_without_climbs_clears_the_old_climb_plan() {
    let gpx = "<gpx><trk><trkseg><trkpt lat=\"48.1\" lon=\"11.5\"><ele>100</ele></trkpt><trkpt lat=\"48.1001\" lon=\"11.5\"><ele>100</ele></trkpt></trkseg></trk></gpx>";
    let route = ok(r#"{"store":"kept","loaded":true,"name":"Flat","points":2,"distance_m":100}"#);
    let mut bench = Bench::connected();
    let answer = load_gpx(
        &mut bench,
        gpx,
        &[&route, "HTTP/1.1 204 No Content\r\n\r\n"],
    );
    assert_eq!(
        answer,
        Ok(Answer::Now(Done { ok: true, text: "Route loaded".into() }.to_value()))
    );
    assert_eq!(bench.heard.len(), 2);
    assert_eq!(bench.heard[0]["method"], "PUT");
    assert_eq!(bench.heard[0]["path"], "/api/course");
    assert_eq!(bench.heard[1]["method"], "DELETE");
    assert_eq!(bench.heard[1]["path"], "/api/climbs");
    let mut bench = Bench::connected();
    let answer = load_gpx(
        &mut bench,
        gpx,
        &[&route, "HTTP/1.1 500 Internal Server Error\r\n\r\n"],
    );
    assert_eq!(
        answer,
        Err(DataError::Unavailable(
            "The bike computer could not clear the old climb plan.".into()
        ))
    );
}

#[test]
fn an_older_bike_computer_without_climb_clear_still_loads_the_route() {
    let gpx = "<gpx><trk><trkseg><trkpt lat=\"48.1\" lon=\"11.5\"><ele>100</ele></trkpt><trkpt lat=\"48.1001\" lon=\"11.5\"><ele>100</ele></trkpt></trkseg></trk></gpx>";
    let route = ok(r#"{"store":"kept","loaded":true,"name":"Flat","points":2,"distance_m":100}"#);
    for status in ["404 Not Found", "405 Method Not Allowed"] {
        let clear = format!("HTTP/1.1 {status}\r\n\r\n");
        let mut bench = Bench::connected();
        let answer = load_gpx(&mut bench, gpx, &[&route, &clear]);
        assert_eq!(
            answer,
            Ok(Answer::Now(Done { ok: true, text: "Route loaded".into() }.to_value())),
            "{status}"
        );
        assert_eq!(bench.heard.len(), 2);
        assert_eq!(bench.heard[1]["method"], "DELETE");
        assert_eq!(bench.heard[1]["path"], "/api/climbs");
    }
}

#[test]
fn the_screen_editor_reads_the_main_page_and_replaces_a_field() {
    let screens = ok(r#"{"version":1,"revision":0,"reset":false,"screens":[{"name":"ride/main","key":0,"override":false,"nodes":"0000000004010000"}]}"#);
    let catalogue = ok(r#"{"version":1,"panel":[240,320],"kinds":{"row":0,"col":1,"stack":2,"leaf":4,"hero":128},"tiles":[{"tile":"field","id":0,"arg":1,"label":"CAD RPM","forms":[[1,1]]},{"tile":"field","id":0,"arg":2,"label":"PWR 3S W","forms":[[1,1]]}]}"#);
    let replies = [screens.as_str(), catalogue.as_str()];
    let Ok(Answer::Now(v)) = Bench::connected().run("screen", &[], &replies) else { panic!() };
    let want = crate::shapes::Screen {
        revision: 0.0,
        changed: false,
        nodes: "0000000004010000".into(),
        root_kind: 0.0,
        row_kind: 0.0,
        col_kind: 1.0,
        stack_kind: 2.0,
        leaf_kind: 4.0,
        hero: 128.0,
        leaves: vec![crate::shapes::ScreenLeaf {
            index: 1.0,
            label: "CAD RPM".into(),
            tile: "field".into(),
            id: 0.0,
            arg: 1.0,
            can_up: false,
            can_down: false,
        }],
        tiles: vec![
            crate::shapes::Tile { tile: "field".into(), id: 0.0, arg: 1.0, label: "CAD RPM".into() },
            crate::shapes::Tile { tile: "field".into(), id: 0.0, arg: 2.0, label: "PWR 3S W".into() },
        ],
    };
    assert_eq!(v, want.to_value());
    let args = [
        Value::Number(0.0),
        Value::str("0000000004010000"),
        Value::Number(4.0),
        Value::Number(128.0),
        Value::Number(1.0),
        Value::Number(0.0),
        Value::Number(2.0),
    ];
    let Ok(Answer::Now(saved)) = ask("saveScreen", &args, &ok(r#"{"revision":1}"#)) else { panic!() };
    assert_eq!(saved, Done { ok: true, text: "Field updated".into() }.to_value());
}

#[test]
fn the_ride_mode_sync_sends_the_name_colour_and_icon() {
    let mut bench = Bench::connected();
    let args = [Value::str("Gravel"), Value::str("orange"), Value::str("trail")];
    let answer = bench.run("saveModeSettings", &args, &[&ok(r#"{"settings":{}}"#)]);
    assert_eq!(answer, Ok(Answer::Now(Done { ok: true, text: "Setting saved".into() }.to_value())));
    assert_eq!(bench.heard[0]["method"], "PUT");
    assert_eq!(bench.heard[0]["path"], "/api/settings?mode_name=Gravel&mode_color=orange&mode_icon=trail");
}

#[test]
fn the_screen_editor_selects_a_page_and_changes_its_root_layout() {
    let screens = ok(r#"{"version":1,"revision":0,"reset":false,"screens":[{"name":"ride/main","key":0,"override":false,"nodes":"0000000004010000"},{"name":"ride/climb","key":1,"override":false,"nodes":"0000000004010000"}]}"#);
    let catalogue = ok(r#"{"version":1,"panel":[240,320],"kinds":{"row":0,"col":1,"stack":2,"leaf":4,"hero":128},"tiles":[{"tile":"field","id":0,"arg":1,"label":"CAD RPM","forms":[[1,1]]}]}"#);
    let mut bench = Bench::connected();
    let args = [Value::str("ride/climb")];
    let answer = bench.run("screen", &args, &[screens.as_str(), catalogue.as_str()]);
    let Ok(Answer::Now(v)) = answer else { panic!("named screen") };
    assert_eq!(
        v,
        crate::shapes::Screen {
            revision: 0.0,
            changed: false,
            nodes: "0000000004010000".into(),
            root_kind: 0.0,
            row_kind: 0.0,
            col_kind: 1.0,
            stack_kind: 2.0,
            leaf_kind: 4.0,
            hero: 128.0,
            leaves: vec![crate::shapes::ScreenLeaf {
                index: 1.0,
                label: "CAD RPM".into(),
                tile: "field".into(),
                id: 0.0,
                arg: 1.0,
                can_up: false,
                can_down: false,
            }],
            tiles: vec![crate::shapes::Tile { tile: "field".into(), id: 0.0, arg: 1.0, label: "CAD RPM".into() }],
        }
        .to_value()
    );
    let edit = [
        Value::Number(0.0),
        Value::str("0000000004010000"),
        Value::Number(4.0),
        Value::Number(128.0),
        Value::Number(0.0),
        Value::Number(1.0),
        Value::Number(2.0),
        Value::str("layout"),
        Value::Number(0.0),
        Value::Number(2.0),
        Value::Number(0.0),
    ];
    let answer = bench.run("editScreen", &edit, &[&ok(r#"{"revision":1}"#)]);
    assert_eq!(answer, Ok(Answer::Now(Done { ok: true, text: "Field updated".into() }.to_value())));
    assert_eq!(bench.heard.last().unwrap()["method"], "PUT");
    assert_eq!(bench.heard.last().unwrap()["path"], "/api/screens/ride/climb?base=0");
    let answer = bench.run("resetScreen", &[Value::Number(1.0)], &[&ok(r#"{"revision":2}"#)]);
    assert_eq!(answer, Ok(Answer::Now(Done { ok: true, text: "Screen reset".into() }.to_value())));
    assert_eq!(bench.heard.last().unwrap()["method"], "DELETE");
    assert_eq!(bench.heard.last().unwrap()["path"], "/api/screens/ride/climb?base=1");
}

#[test]
fn notification_permission_and_settings_use_the_expected_native_ops() {
    for source in ["requestNotifications", "notificationSettings"] {
        let mut bench = Bench::connected();
        let answer = bench.run(source, &[], &[]);
        assert_eq!(
            answer,
            Ok(Answer::Now(Done { ok: true, text: "iPhone notifications allowed".into() }.to_value()))
        );
        let expected = if source == "requestNotifications" { "notifications" } else { "notificationSettings" };
        assert_eq!(bench.natives.last().unwrap()["op"], expected);
    }
}

#[test]
fn a_test_notification_uses_the_native_link() {
    let mut bench = Bench::connected();
    let answer = bench.run("sendTestNotification", &[], &[]);
    assert_eq!(
        answer,
        Ok(Answer::Now(Done { ok: true, text: "Test notification sent".into() }.to_value()))
    );
    assert_eq!(bench.natives.last().unwrap()["op"], "testNotification");
}

#[test]
fn an_empty_map_catalogue_url_is_empty_and_invalid_json_is_rejected() {
    let mut bench = Bench::connected();
    let answer = bench.run("mapCatalogue", &[Value::str("")], &[]);
    assert_eq!(answer, Ok(Answer::Now(crate::shapes::MapCatalogue { regions: Vec::new() }.to_value())));
    assert!(bench.natives.is_empty());

    let mut bench = Bench::connected();
    let answer = bench.run("mapCatalogue", &[Value::str("https://maps.example/bad.json")], &[]);
    assert!(answer.is_err(), "{answer:?}");
}

#[test]
fn notification_decisions_are_worded_in_the_companion() {
    for (decision, text) in [
        ("allow", "iPhone notifications allowed"),
        ("limited", "Selected iPhone apps allowed"),
        ("deny", "Notification forwarding denied"),
        ("undetermined", "Notification forwarding has not been decided yet"),
        ("unknown", "Notification forwarding is unavailable"),
    ] {
        let mut bench = Bench::connected();
        let outcome = module_reply(json!({ "decision": decision }));
        let answer = bench.tornante.parse(&mut bench.store, "requestNotifications", &[], outcome);
        assert_eq!(answer, Ok(Answer::Now(Done { ok: true, text: text.into() }.to_value())));
    }
}

#[test]
fn a_downloaded_map_pack_is_then_read_and_streamed() {
    let mut bench = Bench::connected();
    let args = [Value::str("https://maps.example/area.terrain")];
    let bytes = vec![9u8; 70_000];
    let mut answer = bench.tornante.answer(&mut bench.store, "downloadMap", &args);
    let replies = [
        "HTTP/1.1 200 OK\r\n\r\n{\"state\":\"writing\",\"length\":70000,\"offset\":0}",
        "HTTP/1.1 200 OK\r\n\r\n{\"state\":\"writing\",\"length\":70000,\"offset\":65536}",
        "HTTP/1.1 200 OK\r\n\r\n{\"state\":\"writing\",\"length\":70000,\"offset\":70000}",
        "HTTP/1.1 200 OK\r\n\r\n{\"state\":\"ready\",\"length\":70000}",
    ];
    let mut next = 0;
    loop {
        let Ok(Answer::Later(request)) = &answer else { break };
        let outcome = if request.storage.is_some() {
            Outcome::Storage(
                json!({ "base64": B64.encode(&bytes) })
                    .to_string()
                    .into_bytes(),
            )
        } else {
            let native: Json = serde_json::from_slice(&request.body).unwrap();
            let reply = if native["op"] == "exchange" {
                let reply = replies[next];
                next += 1;
                reply
            } else {
                ""
            };
            bench.swift(&native, reply)
        };
        answer = bench.tornante.parse(&mut bench.store, "downloadMap", &args, outcome);
    }
    assert_eq!(
        answer,
        Ok(Answer::Now(Done { ok: true, text: "Map pack uploaded".into() }.to_value()))
    );
    assert_eq!(bench.natives.last().unwrap()["op"], "exchange");
    assert_eq!(bench.heard[0]["path"], "/api/terrain/begin");
    assert_eq!(bench.heard[3]["path"], "/api/terrain/commit");
}

#[test]
fn settings_read_and_a_setting_is_saved_as_a_query() {
    let raw = ok(r#"{"settings":{"language":"en","units":"metric","clock":"12","temperature":"c","navigation":"heading","cue_style":"full","water":"colored","theme":"night","display":"normal","wheel_mm":2155,"wheel_mode":"auto","chainrings":2,"sprockets":12,"route_surface":"gravel","route_traffic":"quiet"}}"#);
    let Ok(Answer::Now(v)) = ask("appSettings", &[], &raw) else { panic!() };
    let want = crate::shapes::Settings {
        language: "en".into(),
        units: "metric".into(),
        clock: "12".into(),
        temperature: "c".into(),
        navigation: "heading".into(),
        cue_style: "full".into(),
        water: "colored".into(),
        theme: "night".into(),
        display: "normal".into(),
        wheel_mm: 2155.0,
        wheel_mode: "auto".into(),
        chainrings: 2.0,
        sprockets: 12.0,
        mode_name: String::new(),
        mode_color: String::new(),
        mode_icon: String::new(),
        route_surface: "gravel".into(),
        route_traffic: "quiet".into(),
        route_cycleways: String::new(),
    };
    assert_eq!(v, want.to_value());
    let mut bench = Bench::connected();
    let args = [Value::str("units"), Value::str("imperial")];
    let reply = ok(r#"{"settings":{}}"#);
    let answer = bench.run("saveSetting", &args, &[&reply]);
    assert_eq!(answer, Ok(Answer::Now(crate::shapes::Outcome { ok: true, text: "Setting saved".into() }.to_value())));
    assert_eq!(bench.heard[0]["method"], "PUT");
    assert_eq!(bench.heard[0]["path"], "/api/settings?units=imperial");
    let mut bench = Bench::connected();
    let args = [Value::str("route_surface"), Value::str("gravel")];
    assert!(bench.run("saveSetting", &args, &[&reply]).is_ok());
    assert_eq!(bench.heard[0]["path"], "/api/settings?route_surface=gravel");
}

#[test]
fn sensors_read_saved_children_and_nearby_results() {
    let raw = ok(r#"{"searching":false,"calibration":{"state":"idle","offset":null,"failure":null},"sensors":[{"type":120,"number":4242,"transmission":1,"name":"Heart rate","active":true,"connection":"Live","battery":"GOOD","battery_mv":2900,"manufacturer":1,"model":2,"reading":72}]}"#);
    let Ok(Answer::Now(v)) = ask("sensors", &[], &raw) else { panic!() };
    let want = crate::shapes::Sensors {
        searching: false,
        calibration: "idle".into(),
        calibration_offset: 0.0,
        calibration_failure: String::new(),
        sensors: vec![crate::shapes::Sensor {
            kind: 120.0,
            number: 4242.0,
            transmission: 1.0,
            name: "Heart rate".into(),
            active: true,
            connection: "Live".into(),
            battery: "GOOD".into(),
            battery_mv: 2900.0,
            manufacturer: 1.0,
            model: 2.0,
            reading: 72.0,
        }],
    };
    assert_eq!(v, want.to_value());
    let nearby = ok(r#"{"searching":true,"sensors":[{"type":11,"number":1234,"transmission":1,"name":"Power meter","rssi":-50,"saved":false}]}"#);
    let Ok(Answer::Now(v)) = ask("nearby", &[], &nearby) else { panic!() };
    let want = crate::shapes::Nearby {
        searching: true,
        sensors: vec![crate::shapes::NearbySensor {
            kind: 11.0,
            number: 1234.0,
            transmission: 1.0,
            name: "Power meter".into(),
            rssi: -50.0,
            saved: false,
        }],
    };
    assert_eq!(v, want.to_value());
    let mut bench = Bench::connected();
    let args = [Value::Number(11.0), Value::Number(1234.0), Value::Number(1.0)];
    let answer = bench.run("connectSensor", &args, &["HTTP/1.1 204 No Content\r\n\r\n"]);
    assert!(matches!(answer, Ok(Answer::Now(_))));
    assert_eq!(bench.heard[0]["method"], "POST");
    assert_eq!(bench.heard[0]["path"], "/api/sensors/connect?type=11&number=1234&transmission=1");
}

#[test]
fn factory_reset_asks_for_confirmation_and_reports_refusals() {
    let mut bench = Bench::connected();
    let answer = bench.run("factoryReset", &[], &[&ok(r#"{"reset":"accepted"}"#)]);
    assert_eq!(
        answer,
        Ok(Answer::Now(crate::shapes::Outcome { ok: true, text: "Factory reset started".into() }.to_value()))
    );
    assert_eq!(bench.heard[0]["method"], "POST");
    assert_eq!(bench.heard[0]["path"], "/api/factoryreset?confirm=1");
    let mut bench = Bench::connected();
    let refused = Bench::connected().run("factoryReset", &[], &["HTTP/1.1 409 Conflict\r\n\r\n{\"error\":\"unsynced\"}"]);
    assert!(refused.is_err(), "{refused:?}");
    let _ = &mut bench;
}

#[test]
fn a_map_catalogue_lists_a_region_and_its_download_url() {
    let mut bench = Bench::connected();
    let args = [Value::str("https://maps.example/catalogue.json")];
    let answer = bench.run("mapCatalogue", &args, &[]);
    let Ok(Answer::Now(v)) = answer else { panic!("map catalogue") };
    assert_eq!(
        v,
        crate::shapes::MapCatalogue {
            regions: vec![crate::shapes::MapRegion {
                name: "Test Region".into(),
                detail: "10 MB".into(),
                url: "https://maps.example/test.terrain".into(),
            }],
        }
        .to_value()
    );
    assert_eq!(bench.natives.last().unwrap()["op"], "fetchCatalog");
}

#[test]
fn a_map_pack_is_streamed_to_the_bike_computer() {
    assert_eq!(crate::extra::crc32(b"123456789"), 0xCBF43926);
    let mut bench = Bench::connected();
    let args = [Value::str("app:/tmp/picked/map.terrain")];
    let bytes = vec![7u8; 70_000];
    let mut answer = bench.tornante.answer(&mut bench.store, "uploadMap", &args);
    let replies = [
        "HTTP/1.1 200 OK\r\n\r\n{\"state\":\"writing\",\"length\":70000,\"offset\":0}",
        "HTTP/1.1 200 OK\r\n\r\n{\"state\":\"writing\",\"length\":70000,\"offset\":65536}",
        "HTTP/1.1 200 OK\r\n\r\n{\"state\":\"writing\",\"length\":70000,\"offset\":70000}",
        "HTTP/1.1 200 OK\r\n\r\n{\"state\":\"ready\",\"length\":70000}",
    ];
    let mut next = 0;
    loop {
        let Ok(Answer::Later(request)) = &answer else { break };
        let outcome = if request.storage.is_some() {
            Outcome::Storage(
                json!({ "base64": B64.encode(&bytes) })
                    .to_string()
                    .into_bytes(),
            )
        } else {
            let native: Json = serde_json::from_slice(&request.body).unwrap();
            let reply = replies[next];
            next += 1;
            bench.swift(&native, reply)
        };
        answer = bench.tornante.parse(&mut bench.store, "uploadMap", &args, outcome);
    }
    assert_eq!(
        answer,
        Ok(Answer::Now(
            Done { ok: true, text: "Map pack uploaded".into() }.to_value()
        ))
    );
    assert_eq!(bench.heard.len(), 4);
    assert_eq!(bench.heard[0]["method"], "POST");
    assert_eq!(bench.heard[0]["path"], "/api/terrain/begin");
    assert_eq!(bench.heard[1]["path"], "/api/terrain/chunk?offset=0");
    assert_eq!(bench.heard[2]["path"], "/api/terrain/chunk?offset=65536");
    assert_eq!(bench.heard[3]["path"], "/api/terrain/commit");
    let mut meta = Vec::new();
    meta.extend_from_slice(b"VANAMAP1");
    meta.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
    meta.extend_from_slice(&crate::extra::crc32(&bytes).to_le_bytes());
    meta.extend_from_slice(&0u64.to_le_bytes());
    meta.extend_from_slice(b"VANA-MAP        ");
    meta.extend_from_slice(&[0u8; 32]);
    assert_eq!(meta.len(), 76);
    assert_eq!(
        bench.heard[0]["body"].as_str().unwrap(),
        String::from_utf8_lossy(&meta)
    );
}
