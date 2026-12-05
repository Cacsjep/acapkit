//! The camera's events.
//!
//! - `list`: every event the camera knows, read from the event web service through
//!   `acapkit-vapix`, in the form `<ak-event-picker>` shows.
//! - `Events`: the app's own events. `events.stateful("DoorOpen", "Door is open").declare()?`
//!   gives an event that is on or off (`set(true)`), `events.stateless("Ring", "Bell was
//!   pressed").declare()?` one that just happens (`fire()`). See the module `send`.
//!
//! Subscribing to events comes next.
//!
//! An event has a state when one of its data keys is declared as the state: the camera marks that
//! key with `isPropertyState="true"`. It is normally a boolean named `active`, but it can be a
//! text or a number (a relay's `LogicalState`, a recorder's `status`). On the dev camera every
//! event marked `aev:isProperty` has exactly one such key, and no other event has one.

mod send;
mod service;
pub use service::{routes, Source};
pub use send::{Arrived, Builder, Declared, Events, Subscription, Value};

use acapkit_json as json;
use acapkit_vapix::Vapix;

/// One key of an event.
#[derive(Debug, Clone, PartialEq)]
pub struct Key {
    pub name: String,
    /// The name the camera's own pages use for the key, when it gives one.
    pub nice: Option<String>,
    /// The type without its namespace: `boolean`, `int`, `string`, `RelayLogicalState`, ...
    pub kind: String,
    /// The values the camera names as possible, for example the ports of an input.
    pub values: Vec<String>,
    /// A source key says which thing the event is about (a port, a channel); a data key what happened.
    pub source: bool,
    /// This data key is the state of the event.
    pub state: bool,
}

/// One event the camera can send.
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    /// The topic, one part per level, each with its namespace when the camera wrote one:
    /// `tns1:Device/tnsaxis:IO/VirtualInput`.
    pub topic: String,
    /// The name the camera's own pages use.
    pub name: String,
    /// The name of the topic's first level, for grouping.
    pub group: String,
    /// The data key that is the state, if the event has one.
    pub state_key: Option<String>,
    /// The camera's flag `aev:isProperty`.
    pub property: bool,
    /// The camera's flag `isApplicationData`: the event carries data for a program. The camera's
    /// own rule pages do not offer such events.
    pub application: bool,
    pub keys: Vec<Key>,
}

impl Event {
    pub fn has_state(&self) -> bool {
        self.state_key.is_some()
    }

    /// The filter for a subscription: one `<namespace>:topic<i>` per level, and every key with no
    /// value yet. A level without a namespace is in the namespace of the level before it.
    pub fn filter(&self) -> Vec<(String, Option<String>)> {
        let mut out = Vec::new();
        let mut ns = "tns1";
        for (i, part) in self.topic.split('/').enumerate() {
            let name = match part.split_once(':') {
                Some((prefix, name)) => {
                    ns = prefix;
                    name
                }
                None => part,
            };
            out.push((format!("{ns}:topic{i}"), Some(name.to_string())));
        }
        for key in &self.keys {
            out.push((key.name.clone(), None));
        }
        out
    }

    /// The filter for a subscription to this event with chosen values. `chosen` holds key and
    /// value as text (from a query); each is turned into the type of its key. A key that is not
    /// chosen, or chosen as an empty text, matches any value.
    pub fn filter_with(&self, chosen: &[(String, String)]) -> Vec<(String, Option<Value>)> {
        let mut out = Vec::new();
        for (name, value) in self.filter() {
            let key = self.keys.iter().find(|k| k.name == name);
            let value = match key {
                // A part of the topic.
                None => value.map(Value::Text),
                Some(key) => chosen.iter().find(|(k, v)| *k == name && !v.is_empty()).and_then(|(_, text)| match key.kind.as_str() {
                    "boolean" => Some(Value::Bool(matches!(text.as_str(), "true" | "1" | "yes" | "on"))),
                    "int" | "integer" | "long" | "short" => text.parse().ok().map(Value::Int),
                    "double" | "float" => text.parse().ok().map(Value::Double),
                    _ => Some(Value::Text(text.clone())),
                }),
            };
            out.push((name, value));
        }
        out
    }

    pub fn to_json(&self) -> String {
        let keys: Vec<String> = self
            .keys
            .iter()
            .map(|k| format!("{{\"name\":{},\"nice\":{},\"type\":{},\"values\":{},\"source\":{},\"state\":{}}}", json::string(&k.name), k.nice.as_deref().map(json::string).unwrap_or_else(|| "null".into()), json::string(&k.kind), json::strings(&k.values), k.source, k.state))
            .collect();
        let filter: Vec<String> = self.filter().iter().map(|(k, v)| format!("{}:{}", json::string(k), v.as_deref().map(json::string).unwrap_or_else(|| "null".into()))).collect();
        format!(
            "{{\"topic\":{},\"name\":{},\"group\":{},\"state\":{},\"property\":{},\"application\":{},\"keys\":[{}],\"filter\":{{{}}}}}",
            json::string(&self.topic),
            json::string(&self.name),
            json::string(&self.group),
            self.has_state(),
            self.property,
            self.application,
            keys.join(","),
            filter.join(",")
        )
    }
}

/// `{"events":[...]}`, the answer of `GET api/op/events`.
pub fn to_json(events: &[Event]) -> String {
    let list: Vec<String> = events.iter().map(Event::to_json).collect();
    format!("{{\"events\":[{}]}}", list.join(","))
}

const REQUEST: &str = "<?xml version=\"1.0\" encoding=\"utf-8\"?><s:Envelope xmlns:s=\"http://www.w3.org/2003/05/soap-envelope\"><s:Body><GetEventInstances xmlns=\"http://www.axis.com/vapix/ws/event1\"/></s:Body></s:Envelope>";

/// Reads every event the camera knows. The error is a sentence for the user.
pub fn list(vapix: &Vapix) -> Result<Vec<Event>, String> {
    let answer = vapix.post("/vapix/services", "application/soap+xml; action=http://www.axis.com/vapix/ws/event1/GetEventInstances", REQUEST.as_bytes()).map_err(|e| format!("The camera's list of events could not be read: {}", e.message))?;
    if answer.status != 200 {
        return Err(format!("The camera's list of events could not be read: the camera answered {}", answer.status));
    }
    Ok(parse(&answer.text()))
}

// ---- reading the answer: a small walk over the tags, no XML library ----

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// The part of a name after its namespace.
fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

fn attribute(attributes: &[(String, String)], name: &str) -> Option<String> {
    attributes.iter().find(|(n, _)| local(n) == name).map(|(_, v)| v.clone())
}

/// The name and the attributes of an opening tag's inside (`a:b x="1" y='2'`).
fn tag(inside: &str) -> (String, Vec<(String, String)>) {
    let inside = inside.trim();
    let name_end = inside.find(|c: char| c.is_whitespace()).unwrap_or(inside.len());
    let name = inside[..name_end].to_string();
    let mut attributes = Vec::new();
    let mut rest = inside[name_end..].trim_start();
    while let Some(equals) = rest.find('=') {
        let key = rest[..equals].trim().to_string();
        let after = rest[equals + 1..].trim_start();
        let Some(quote) = after.chars().next().filter(|c| *c == '"' || *c == '\'') else { break };
        let Some(close) = after[1..].find(quote) else { break };
        attributes.push((key, unescape(&after[1..1 + close])));
        rest = after[close + 2..].trim_start();
    }
    (name, attributes)
}

struct Level {
    name: String,
    nice: Option<String>,
    application: bool,
}

/// The event that the levels and one message make.
fn event(levels: &[Level], mut m: Message) -> Event {
    // The camera names possible values in no order: numbers are put in theirs.
    for key in &mut m.keys {
        if key.values.iter().all(|v| v.parse::<f64>().is_ok()) {
            key.values.sort_by(|a, b| a.parse::<f64>().unwrap().total_cmp(&b.parse::<f64>().unwrap()));
        }
    }
    // A camera that marks no key (older systems): a property's boolean data key is its state.
    if m.property && !m.keys.iter().any(|k| k.state) {
        let guess = m.keys.iter().filter(|k| !k.source && k.kind == "boolean").max_by_key(|k| k.name == "active").map(|k| k.name.clone());
        for key in &mut m.keys {
            key.state = Some(&key.name) == guess.as_ref();
        }
    }
    let last = levels.last().unwrap();
    Event {
        topic: levels.iter().map(|l| l.name.as_str()).collect::<Vec<_>>().join("/"),
        name: last.nice.clone().unwrap_or_else(|| local(&last.name).to_string()),
        group: levels[0].nice.clone().unwrap_or_else(|| local(&levels[0].name).to_string()),
        state_key: m.keys.iter().find(|k| k.state).map(|k| k.name.clone()),
        property: m.property,
        application: m.application || levels.iter().any(|l| l.application),
        keys: m.keys,
    }
}

#[derive(Default)]
struct Message {
    property: bool,
    application: bool,
    source: bool,
    keys: Vec<Key>,
    /// Inside a `Value` element: its text is a possible value of the last key.
    in_value: bool,
}

/// Reads the answer of GetEventInstances: every event, also those marked as application data.
pub fn parse(xml: &str) -> Vec<Event> {
    let mut events = Vec::new();
    let mut levels: Vec<Level> = Vec::new();
    let mut message: Option<Message> = None;
    let mut inside = false;
    let mut at = 0;
    while let Some(open) = xml[at..].find('<') {
        let text = &xml[at..at + open];
        if let Some(m) = message.as_mut() {
            if m.in_value && !text.trim().is_empty() {
                if let Some(key) = m.keys.last_mut() {
                    key.values.push(unescape(text.trim()));
                }
            }
        }
        let start = at + open + 1;
        let Some(close) = xml[start..].find('>') else { break };
        let body = &xml[start..start + close];
        at = start + close + 1;
        if body.starts_with('?') || body.starts_with('!') {
            continue;
        }
        if let Some(name) = body.strip_prefix('/') {
            let name = local(name.trim());
            if !inside {
                continue;
            }
            match (name, message.as_mut()) {
                ("TopicSet", _) => break,
                ("Value", Some(m)) => m.in_value = false,
                ("MessageInstance", Some(_)) => {
                    let m = message.take().unwrap();
                    if !levels.is_empty() {
                        events.push(event(&levels, m));
                    }
                }
                (_, Some(_)) => {}
                (_, None) => {
                    levels.pop();
                }
            }
            continue;
        }
        let closed = body.ends_with('/');
        let (name, attributes) = tag(body.trim_end_matches('/'));
        if !inside {
            inside = local(&name) == "TopicSet";
            continue;
        }
        match message.as_mut() {
            Some(m) => match local(&name) {
                "SourceInstance" => m.source = true,
                "DataInstance" => m.source = false,
                "SimpleItemInstance" => {
                    let kind = attribute(&attributes, "Type").unwrap_or_default();
                    let state = !m.source && attribute(&attributes, "isPropertyState").as_deref() == Some("true");
                    m.keys.push(Key { name: attribute(&attributes, "Name").unwrap_or_default(), nice: attribute(&attributes, "NiceName"), kind: local(&kind).to_string(), values: Vec::new(), source: m.source, state });
                }
                "Value" => m.in_value = !closed,
                _ => {}
            },
            None if local(&name) == "MessageInstance" => {
                let yes = |a: &str| attribute(&attributes, a).as_deref() == Some("true");
                let m = Message { property: yes("isProperty"), application: yes("isApplicationData"), ..Message::default() };
                if closed {
                    // An event without any key.
                    if !levels.is_empty() {
                        events.push(event(&levels, m));
                    }
                } else {
                    message = Some(m);
                }
            }
            None => {
                if !closed {
                    levels.push(Level { name, nice: attribute(&attributes, "NiceName"), application: attribute(&attributes, "isApplicationData").as_deref() == Some("true") });
                }
            }
        }
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;

    // In the form the dev camera answers (AXIS OS 12): the state key is marked, and
    // isApplicationData sits on the topic's element.
    const ANSWER: &str = r#"<?xml version="1.0"?><SOAP-ENV:Envelope xmlns:aev="x"><SOAP-ENV:Body><aev:GetEventInstancesResponse><wstop:TopicSet>
  <tns1:Device aev:NiceName="Device"><tnsaxis:IO aev:NiceName="I/O">
   <VirtualInput wstop:topic="true" aev:NiceName="Virtual input">
    <aev:MessageInstance aev:isProperty="true">
     <aev:SourceInstance><aev:SimpleItemInstance aev:NiceName="Port number" Type="xsd:int" Name="port"><aev:Value>10</aev:Value><aev:Value>2</aev:Value><aev:Value>1</aev:Value></aev:SimpleItemInstance></aev:SourceInstance>
     <aev:DataInstance><aev:SimpleItemInstance isPropertyState="true" Type="xsd:boolean" Name="active"></aev:SimpleItemInstance></aev:DataInstance>
    </aev:MessageInstance>
   </VirtualInput></tnsaxis:IO>
   <Trigger><Relay wstop:topic="true" isApplicationData="true" aev:NiceName="Relays and Outputs"><aev:MessageInstance aev:isProperty="true">
     <aev:SourceInstance><aev:SimpleItemInstance Type="tt:ReferenceToken" Name="RelayToken"><aev:Value>1</aev:Value></aev:SimpleItemInstance></aev:SourceInstance>
     <aev:DataInstance><aev:SimpleItemInstance isPropertyState="true" Type="tt:RelayLogicalState" Name="LogicalState"></aev:SimpleItemInstance></aev:DataInstance>
   </aev:MessageInstance></Relay></Trigger>
  </tns1:Device>
  <tns1:RuleEngine><tnsaxis:Counter wstop:topic="true" aev:NiceName="A &amp; B"><aev:MessageInstance>
    <aev:DataInstance><aev:SimpleItemInstance Type="xsd:boolean" Name="flag"/><aev:SimpleItemInstance Type="xsd:int" Name="count"/></aev:DataInstance>
  </aev:MessageInstance></tnsaxis:Counter>
  <tnsaxis:Ping wstop:topic="true"><aev:MessageInstance/></tnsaxis:Ping>
  <tnsaxis:Old wstop:topic="true"><aev:MessageInstance aev:isProperty="true"><aev:DataInstance><aev:SimpleItemInstance Type="xsd:boolean" Name="on"/></aev:DataInstance></aev:MessageInstance></tnsaxis:Old></tns1:RuleEngine>
 </wstop:TopicSet></aev:GetEventInstancesResponse></SOAP-ENV:Body></SOAP-ENV:Envelope>"#;

    #[test]
    fn the_list_is_read() {
        let events = parse(ANSWER);
        assert_eq!(events.iter().map(|e| e.topic.as_str()).collect::<Vec<_>>(), ["tns1:Device/tnsaxis:IO/VirtualInput", "tns1:Device/Trigger/Relay", "tns1:RuleEngine/tnsaxis:Counter", "tns1:RuleEngine/tnsaxis:Ping", "tns1:RuleEngine/tnsaxis:Old"]);
        let input = &events[0];
        assert_eq!((input.name.as_str(), input.group.as_str(), input.property, input.application), ("Virtual input", "Device", true, false));
        assert_eq!(input.keys[0], Key { name: "port".into(), nice: Some("Port number".into()), kind: "int".into(), values: vec!["1".into(), "2".into(), "10".into()], source: true, state: false });
        assert_eq!(input.keys[1], Key { name: "active".into(), nice: None, kind: "boolean".into(), values: vec![], source: false, state: true });
    }

    #[test]
    fn the_key_declared_as_state_is_the_state() {
        let events = parse(ANSWER);
        assert_eq!(events[0].state_key.as_deref(), Some("active"));
        // A state need not be a boolean.
        assert_eq!((events[1].state_key.as_deref(), events[1].keys[1].kind.as_str(), events[1].application), (Some("LogicalState"), "RelayLogicalState", true));
        // A boolean data key alone does not make a state: the event must be a property.
        assert!(!events[2].has_state());
        assert_eq!(events[2].name, "A & B");
        assert!(events[3].keys.is_empty() && !events[3].has_state());
        // A property whose keys are not marked (an older system): its boolean data key is taken.
        assert_eq!(events[4].state_key.as_deref(), Some("on"));
    }

    #[test]
    fn chosen_values_get_the_type_of_their_key() {
        let events = parse(ANSWER);
        let filter = events[0].filter_with(&[("port".into(), "2".into()), ("active".into(), "".into()), ("other".into(), "x".into())]);
        assert_eq!(filter[0], ("tns1:topic0".to_string(), Some(Value::Text("Device".into()))));
        assert_eq!(filter[3], ("port".to_string(), Some(Value::Int(2))));
        assert_eq!(filter[4], ("active".to_string(), None));
        assert_eq!(filter.len(), 5);
    }

    #[test]
    fn the_filter_carries_the_namespace_forward() {
        let events = parse(ANSWER);
        let filter = events[0].filter();
        assert_eq!(filter[0], ("tns1:topic0".to_string(), Some("Device".to_string())));
        assert_eq!(filter[2], ("tnsaxis:topic2".to_string(), Some("VirtualInput".to_string())));
        assert_eq!(filter[4], ("active".to_string(), None));
        let text = to_json(&events[..1]);
        assert!(text.contains("\"filter\":{\"tns1:topic0\":\"Device\",\"tnsaxis:topic1\":\"IO\",\"tnsaxis:topic2\":\"VirtualInput\",\"port\":null,\"active\":null}"), "{text}");
        assert!(text.contains("{\"name\":\"active\",\"nice\":null,\"type\":\"boolean\",\"values\":[],\"source\":false,\"state\":true}"), "{text}");
        assert!(text.contains("\"application\":false"), "{text}");
    }
}
