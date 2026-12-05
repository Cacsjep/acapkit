//! A data hub in memory: what `Hub::stand_in` runs on. It follows what a camera did (AXIS OS
//! 12.11): a definition needs a name, a description, a version and a data schema; the durability
//! is VOLATILE or CACHED; data of a topic with keys goes to an instance that was made before; a
//! subscription needs a topic name in every filter and gets kept samples first when it asks for
//! them. Expressions over the data are not worked out: they let everything through.

use crate::{Instance, Keys, OnData, OnInstance, OnTopic, OnWanted, Sample, Subscription, AUTHORIZATION_FAILED, INSTANCE_EXISTS, INSTANCES_NOT_SUPPORTED, INVALID_DATA, INVALID_INSTANCE, INVALID_PARAMS, INVALID_TOPIC, TOPIC_EXISTS};
use acapkit_json as json;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};

type No = (u32, &'static str);

struct Topic {
    definition: String,
    /// The names of the keys, and whether each is a whole number.
    keys: Vec<(String, bool)>,
    /// How many samples are kept per instance: 0 for a topic that keeps none.
    kept: usize,
    instances: Vec<(Keys, String)>,
    samples: Vec<(Option<Keys>, Sample)>,
}

struct Reader {
    id: u64,
    wanted: Subscription,
    data: Option<OnData>,
    topic: Option<OnTopic>,
    instance: Option<OnInstance>,
}

/// What a writer said it can produce, and whether it was told that someone wants it.
struct Production {
    id: u64,
    topic: String,
    listener: Weak<Mutex<Option<OnWanted>>>,
    wanted: bool,
}

#[derive(Default)]
pub struct Fake {
    topics: Mutex<BTreeMap<String, Topic>>,
    readers: Mutex<Vec<Reader>>,
    productions: Mutex<Vec<Production>>,
    next: AtomicU64,
}

fn passes(wanted: &Subscription, topic: &str, keys: Option<&Keys>) -> bool {
    wanted.filters.iter().any(|f| f.topics.iter().any(|t| t == topic) && (f.instances.is_empty() || keys.is_some_and(|k| f.instances.iter().any(|i| i.same(k)))))
}

impl Fake {
    pub fn next_id(&self) -> u64 {
        self.next.fetch_add(1, Ordering::Relaxed) + 1
    }

    fn topics(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, Topic>> {
        self.topics.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The listeners that want something, copied out so that none runs under a lock.
    fn listeners<T>(&self, pick: impl Fn(&Reader) -> Option<T>) -> Vec<T> {
        self.readers.lock().unwrap_or_else(|e| e.into_inner()).iter().filter_map(pick).collect()
    }

    pub fn topics_list(&self) -> Vec<String> {
        self.topics().keys().cloned().collect()
    }

    pub fn definition(&self, name: &str) -> Option<String> {
        self.topics().get(name).map(|t| t.definition.clone())
    }

    /// A writer says it can produce data of a topic. It is told at once when someone reads already.
    pub fn produce(&self, topic: &str, listener: &Arc<Mutex<Option<OnWanted>>>) -> u64 {
        let id = self.next_id();
        self.productions.lock().unwrap_or_else(|e| e.into_inner()).push(Production { id, topic: topic.to_string(), listener: Arc::downgrade(listener), wanted: false });
        self.tell_producers();
        id
    }

    pub fn stop_producing(&self, id: u64) {
        self.productions.lock().unwrap_or_else(|e| e.into_inner()).retain(|p| p.id != id);
    }

    /// Tells every writer whose production began or stopped being wanted. Writers that are gone are forgotten.
    fn tell_producers(&self) {
        let changed: Vec<(Arc<Mutex<Option<OnWanted>>>, u64, bool)> = {
            let mut productions = self.productions.lock().unwrap_or_else(|e| e.into_inner());
            productions.retain(|p| p.listener.strong_count() > 0);
            productions.iter_mut().filter_map(|p| {
                let now = self.wanted(&p.topic);
                (now != p.wanted).then(|| { p.wanted = now; p.listener.upgrade().map(|l| (l, p.id, now)) }).flatten()
            }).collect()
        };
        for (slot, id, wanted) in changed {
            let listener = slot.lock().unwrap_or_else(|e| e.into_inner()).clone();
            if let Some(listener) = listener {
                listener(id, wanted);
            }
        }
    }

    /// `allowed`: the topics the app's manifest would name, when the stand-in was told them.
    pub fn create(&self, definition: &str, allowed: Option<&[String]>) -> Result<String, No> {
        const FORM: No = (INVALID_PARAMS, "Request is invalid: a definition needs topic_name, description, version and data_schema");
        let parsed = json::parse(definition).map_err(|_| FORM)?;
        let name = parsed.get("topic_name").and_then(|n| n.as_str()).filter(|n| !n.is_empty()).ok_or(FORM)?.to_string();
        if name.starts_with("com.axis.") || allowed.is_some_and(|a| !a.contains(&name)) {
            return Err((AUTHORIZATION_FAILED, "The user is not allowed to perform this action"));
        }
        // The other form the device takes names maturity, reach and exposure in place of the version.
        let versioned = parsed.get("version").is_some() && parsed.get("data_schema").is_some();
        let rated = parsed.get("maturity").is_some() && parsed.get("reach").is_some() && parsed.get("exposure").is_some() && parsed.get("qos").is_some();
        if parsed.get("description").is_none() || !(versioned || rated) {
            return Err(FORM);
        }
        let keys: Vec<(String, bool)> = parsed.get("keys").and_then(|k| k.as_list()).map(|keys| keys.iter().filter_map(|k| Some((k.get("name")?.as_str()?.to_string(), k.get("type").and_then(|t| t.as_str()) != Some("string")))).collect()).unwrap_or_default();
        let qos = parsed.get("qos");
        let kept = match qos.and_then(|q| q.get("durability")).and_then(|d| d.as_str()) {
            None | Some("VOLATILE") => 0,
            Some("CACHED") => qos.and_then(|q| q.get("max_samples")).and_then(|m| m.as_f64()).map_or(1, |m| m as usize),
            Some("PERSISTENT") => return Err((INVALID_PARAMS, "Persistent durability is not yet supported")),
            Some(_) => return Err((INVALID_PARAMS, "Request is invalid: the durability is not one of [\"VOLATILE\",\"CACHED\",\"PERSISTENT\"]")),
        };
        {
            let mut topics = self.topics();
            if topics.contains_key(&name) {
                return Err((TOPIC_EXISTS, "Topic already exists"));
            }
            topics.insert(name.clone(), Topic { definition: definition.to_string(), keys, kept, instances: Vec::new(), samples: Vec::new() });
        }
        for listener in self.listeners(|r| r.wanted.topic_updates.then(|| r.topic.clone()).flatten()) {
            listener(&name, true);
        }
        Ok(name)
    }

    pub fn delete(&self, name: &str) -> Result<(), No> {
        self.topics().remove(name).ok_or((INVALID_TOPIC, "Topic does not exist"))?;
        for listener in self.listeners(|r| r.wanted.topic_updates.then(|| r.topic.clone()).flatten()) {
            listener(name, false);
        }
        Ok(())
    }

    pub fn instances(&self, topic: &str) -> Option<Vec<Instance>> {
        self.topics().get(topic).map(|t| t.instances.iter().map(|(keys, info)| Instance { topic: topic.to_string(), keys: keys.clone(), info: info.clone() }).collect())
    }

    pub fn create_instance(&self, topic: &str, keys: &Keys, info: &str) -> Result<(), No> {
        {
            let mut topics = self.topics();
            let t = topics.get_mut(topic).ok_or((INVALID_TOPIC, "Topic does not exist"))?;
            if t.keys.is_empty() {
                return Err((INSTANCES_NOT_SUPPORTED, "This topic does not support instances"));
            }
            if t.instances.iter().any(|(k, _)| k.same(keys)) {
                return Err((INSTANCE_EXISTS, "Instance already exists"));
            }
            t.instances.push((keys.clone(), info.to_string()));
        }
        let instance = Instance { topic: topic.to_string(), keys: keys.clone(), info: info.to_string() };
        for listener in self.listeners(|r| (r.wanted.instance_updates && passes(&r.wanted, topic, Some(keys))).then(|| r.instance.clone()).flatten()) {
            listener(&instance, true);
        }
        Ok(())
    }

    /// One instance, or all of them with `None`.
    pub fn delete_instance(&self, topic: &str, keys: Option<&Keys>) -> Result<(), No> {
        let gone: Vec<(Keys, String)> = {
            let mut topics = self.topics();
            let t = topics.get_mut(topic).ok_or((INVALID_TOPIC, "Topic does not exist"))?;
            let (gone, stay): (Vec<_>, Vec<_>) = std::mem::take(&mut t.instances).into_iter().partition(|(k, _)| keys.is_none_or(|wanted| wanted.same(k)));
            t.instances = stay;
            t.samples.retain(|(k, _)| !k.as_ref().is_some_and(|k| gone.iter().any(|(g, _)| g.same(k))));
            gone
        };
        if keys.is_some() && gone.is_empty() {
            return Err((INVALID_INSTANCE, "Instance does not exist"));
        }
        for (keys, info) in gone {
            let instance = Instance { topic: topic.to_string(), keys: keys.clone(), info };
            for listener in self.listeners(|r| (r.wanted.instance_updates && passes(&r.wanted, topic, Some(&keys))).then(|| r.instance.clone()).flatten()) {
                listener(&instance, false);
            }
        }
        Ok(())
    }

    pub fn write(&self, topic: &str, keys: Option<&Keys>, data: &str, time_ms: Option<i64>) -> Result<(), No> {
        let parsed = json::parse(data).map_err(|_| (INVALID_DATA, "The data is not JSON"))?;
        // Without keys the device looks for them in the data.
        let found: Option<Keys> = match keys {
            Some(keys) => Some(keys.clone()),
            None => self.topics().get(topic).filter(|t| !t.keys.is_empty()).map(|t| {
                t.keys.iter().try_fold(Keys::new(), |keys, (name, whole)| {
                    let value = parsed.get(name)?;
                    Some(if *whole { keys.whole(name, value.as_f64()? as i64) } else { keys.text(name, value.as_str()?) })
                })
            }).map_or(Ok(None), |keys| keys.map(Some).ok_or((INVALID_DATA, "Expected topic_data to include the keys")))?,
        };
        let keys = found.as_ref();
        let now = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
        let sample = Sample { topic: topic.to_string(), id: self.next_id(), historical: false, time_ms: time_ms.unwrap_or_else(now), json: data.to_string() };
        {
            let mut topics = self.topics();
            let t = topics.get_mut(topic).ok_or((INVALID_TOPIC, "Topic does not exist"))?;
            let keys = if t.keys.is_empty() { None } else { keys };
            if !t.keys.is_empty() && !keys.is_some_and(|k| t.instances.iter().any(|(i, _)| i.same(k))) {
                return Err((INVALID_INSTANCE, "Instance does not exist"));
            }
            if t.kept > 0 {
                t.samples.push((keys.cloned(), sample.clone()));
                // The oldest of the same instance gives way.
                let of_same: Vec<usize> = t.samples.iter().enumerate().filter(|(_, (k, _))| match (k, keys) {
                    (Some(a), Some(b)) => a.same(b),
                    (None, None) => true,
                    _ => false,
                }).map(|(i, _)| i).collect();
                if of_same.len() > t.kept {
                    t.samples.remove(of_same[0]);
                }
            }
        }
        for listener in self.listeners(|r| (r.wanted.data && passes(&r.wanted, topic, keys)).then(|| r.data.clone()).flatten()) {
            listener(&sample);
        }
        Ok(())
    }

    /// Whether anyone reads the data of a topic.
    pub fn wanted(&self, topic: &str) -> bool {
        self.readers.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|r| r.wanted.data && r.wanted.filters.iter().any(|f| f.topics.iter().any(|t| t == topic)))
    }

    pub fn subscribe(&self, id: u64, wanted: Subscription, data: Option<OnData>, topic: Option<OnTopic>, instance: Option<OnInstance>) -> Result<(), No> {
        if wanted.filters.is_empty() || wanted.filters.iter().any(|f| f.topics.is_empty()) {
            return Err((INVALID_PARAMS, "At least one topic filter must be provided."));
        }
        self.unsubscribe(id);
        let old: Vec<Sample> = if wanted.from_oldest && wanted.data {
            self.topics().iter().flat_map(|(name, t)| t.samples.iter().filter(|(k, _)| passes(&wanted, name, k.as_ref())).map(|(_, s)| Sample { historical: true, ..s.clone() }).collect::<Vec<_>>()).collect()
        } else {
            Vec::new()
        };
        if let Some(listener) = &data {
            for sample in &old {
                listener(sample);
            }
        }
        self.readers.lock().unwrap_or_else(|e| e.into_inner()).push(Reader { id, wanted, data, topic, instance });
        self.tell_producers();
        Ok(())
    }

    pub fn unsubscribe(&self, id: u64) {
        self.readers.lock().unwrap_or_else(|e| e.into_inner()).retain(|r| r.id != id);
        self.tell_producers();
    }
}
