//! The camera's events.
//!
//! For now: the list of every event the camera knows (`list`), read from the event web service
//! through `acapkit-vapix`, in the form `<ak-event-picker>` shows. Declaring, sending and
//! subscribing through `libaxevent` come next.
//!
//! An event has a state when it carries a boolean data item, normally `active`; that item is the
//! state. The camera's own flag `aev:isProperty` is reported as `property` and does not decide.

use acapkit_json as json;
use acapkit_vapix::Vapix;

/// One key of an event.
#[derive(Debug, Clone, PartialEq)]
pub struct Key {
    pub name: String,
    /// The type without `xsd:`: `boolean`, `int`, `string`, ...
    pub kind: String,
    /// The values the camera names as possible, for example the ports of an input.
    pub values: Vec<String>,
    /// A source key says which thing the event is about (a port, a channel); a data key what happened.
    pub source: bool,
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
    /// The boolean data key that is the state, if the event has one.
    pub state_key: Option<String>,
    /// The camera's flag `aev:isProperty`.
    pub property: bool,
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

    pub fn to_json(&self) -> String {
        let keys: Vec<String> = self
            .keys
            .iter()
            .map(|k| format!("{{\"name\":{},\"type\":{},\"values\":{},\"source\":{},\"state\":{}}}", json::string(&k.name), json::string(&k.kind), json::strings(&k.values), k.source, self.state_key.as_deref() == Some(k.name.as_str())))
            .collect();
        let filter: Vec<String> = self.filter().iter().map(|(k, v)| format!("{}:{}", json::string(k), v.as_deref().map(json::string).unwrap_or_else(|| "null".into()))).collect();
        format!(
            "{{\"topic\":{},\"name\":{},\"group\":{},\"state\":{},\"property\":{},\"keys\":[{}],\"filter\":{{{}}}}}",
            json::string(&self.topic),
            json::string(&self.name),
            json::string(&self.group),
            self.has_state(),
            self.property,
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

/// Reads the answer of GetEventInstances. Events marked as application data are left out: they
/// carry data for a program, not something a person picks.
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
                    let mut m = message.take().unwrap();
                    // The camera names possible values in no order: numbers are put in theirs.
                    for key in &mut m.keys {
                        if key.values.iter().all(|v| v.parse::<f64>().is_ok()) {
                            key.values.sort_by(|a, b| a.parse::<f64>().unwrap().total_cmp(&b.parse::<f64>().unwrap()));
                        }
                    }
                    if !m.application && !levels.is_empty() {
                        let state_key = m.keys.iter().filter(|k| !k.source && k.kind == "boolean").max_by_key(|k| k.name == "active").map(|k| k.name.clone());
                        let last = levels.last().unwrap();
                        events.push(Event {
                            topic: levels.iter().map(|l| l.name.as_str()).collect::<Vec<_>>().join("/"),
                            name: last.nice.clone().unwrap_or_else(|| local(&last.name).to_string()),
                            group: levels[0].nice.clone().unwrap_or_else(|| local(&levels[0].name).to_string()),
                            state_key,
                            property: m.property,
                            keys: m.keys,
                        });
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
                    m.keys.push(Key { name: attribute(&attributes, "Name").unwrap_or_default(), kind: local(&kind).to_string(), values: Vec::new(), source: m.source });
                }
                "Value" => m.in_value = !closed,
                _ => {}
            },
            None if local(&name) == "MessageInstance" => {
                let yes = |a: &str| attribute(&attributes, a).as_deref() == Some("true");
                let m = Message { property: yes("isProperty"), application: yes("isApplicationData"), ..Message::default() };
                if closed {
                    // An event without any key.
                    if !m.application && !levels.is_empty() {
                        let last = levels.last().unwrap();
                        events.push(Event {
                            topic: levels.iter().map(|l| l.name.as_str()).collect::<Vec<_>>().join("/"),
                            name: last.nice.clone().unwrap_or_else(|| local(&last.name).to_string()),
                            group: levels[0].nice.clone().unwrap_or_else(|| local(&levels[0].name).to_string()),
                            state_key: None,
                            property: m.property,
                            keys: Vec::new(),
                        });
                    }
                } else {
                    message = Some(m);
                }
            }
            None => {
                if !closed {
                    levels.push(Level { name, nice: attribute(&attributes, "NiceName") });
                }
            }
        }
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANSWER: &str = r#"<?xml version="1.0"?><SOAP-ENV:Envelope xmlns:aev="x"><SOAP-ENV:Body><aev:GetEventInstancesResponse><wstop:TopicSet>
  <tns1:Device aev:NiceName="Device"><tnsaxis:IO aev:NiceName="I/O">
   <VirtualInput wstop:topic="true" aev:NiceName="Virtual input">
    <aev:MessageInstance aev:isProperty="true">
     <aev:SourceInstance><aev:SimpleItemInstance Type="xsd:int" Name="port"><aev:Value>10</aev:Value><aev:Value>2</aev:Value><aev:Value>1</aev:Value></aev:SimpleItemInstance></aev:SourceInstance>
     <aev:DataInstance><aev:SimpleItemInstance Type="xsd:boolean" Name="active"/></aev:DataInstance>
    </aev:MessageInstance>
   </VirtualInput>
   <tnsaxis:Secret wstop:topic="true"><aev:MessageInstance aev:isApplicationData="true"><aev:DataInstance><aev:SimpleItemInstance Type="xsd:string" Name="blob"/></aev:DataInstance></aev:MessageInstance></tnsaxis:Secret>
  </tnsaxis:IO></tns1:Device>
  <tns1:RuleEngine><tnsaxis:Counter wstop:topic="true" aev:NiceName="A &amp; B"><aev:MessageInstance>
    <aev:DataInstance><aev:SimpleItemInstance Type="xsd:int" Name="count"/></aev:DataInstance>
  </aev:MessageInstance></tnsaxis:Counter>
  <tnsaxis:Ping wstop:topic="true"><aev:MessageInstance/></tnsaxis:Ping></tns1:RuleEngine>
 </wstop:TopicSet></aev:GetEventInstancesResponse></SOAP-ENV:Body></SOAP-ENV:Envelope>"#;

    #[test]
    fn the_list_is_read() {
        let events = parse(ANSWER);
        assert_eq!(events.iter().map(|e| e.topic.as_str()).collect::<Vec<_>>(), ["tns1:Device/tnsaxis:IO/VirtualInput", "tns1:RuleEngine/tnsaxis:Counter", "tns1:RuleEngine/tnsaxis:Ping"]);
        let input = &events[0];
        assert_eq!((input.name.as_str(), input.group.as_str(), input.property), ("Virtual input", "Device", true));
        assert_eq!(input.keys[0], Key { name: "port".into(), kind: "int".into(), values: vec!["1".into(), "2".into(), "10".into()], source: true });
        assert_eq!(input.keys[1], Key { name: "active".into(), kind: "boolean".into(), values: vec![], source: false });
    }

    #[test]
    fn a_boolean_data_key_is_the_state() {
        let events = parse(ANSWER);
        assert_eq!(events[0].state_key.as_deref(), Some("active"));
        assert!(!events[1].has_state(), "a count is not a state");
        assert_eq!(events[1].name, "A & B");
        assert!(events[2].keys.is_empty() && !events[2].has_state());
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
        assert!(text.contains("{\"name\":\"active\",\"type\":\"boolean\",\"values\":[],\"source\":false,\"state\":true}"), "{text}");
    }
}
