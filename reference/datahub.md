# Device Data Hub

Named topics that the device and its apps write JSON data to and read JSON data from. The device
publishes its own state there (processor, memory, flash, SD card, streams) and its scene metadata
(frames, object tracks); two apps talk to each other through a topic of their own. It takes the
place of the Message Broker (Metadata Broker, `libmdb`), which Axis removes with AXIS OS 13.

Crate: `acapkit-datahub`. Example app: `examples/hub` (`akhub`).

Everything marked **measured** was seen with `examples/hub` on the dev camera (AXIS P3265-V,
ARTPEC-8, AXIS OS 12.11.147, December 2026). Everything marked **Axis** is from Axis' developer
documentation and was not tried. Where the two differ, the measured one is what the kit does.

## 1. What an app needs

| Need | Value | Source |
| --- | --- | --- |
| AXIS OS | 12.11 or later | Axis: "available starting with AXIS OS 12.11"; the API came with Native SDK 12.10 |
| Chips | ARTPEC-7, ARTPEC-8, ARTPEC-9, Ambarella CV25, CV75 | Axis |
| Manifest schema | 2.2.0 or later (the first with `deviceDataHub`; 2.3.0 came with AXIS OS 13) | Axis |
| Manifest entry | `resources.deviceDataHub.enabled: true` | measured: the connection works with it; microapp saw it refused without |
| For a topic of its own | an entry in `resources.deviceDataHub.accessControlList` | measured: code 23 without |
| Library on the device | `libdevice-data-hub-client-c.so.0` | measured |
| pkg-config name in the SDK | `device-data-hub-client-c` (version 0.1.0 in SDK 12.11.0). The kit does not link it: it is opened at run time | SDK image |
| Group, D-Bus method, GLib loop | none | measured |
| Login | none: the device takes the app's Linux user, `acap-<appName>` | measured: the refusal names `User 'acap-akhub'` |

With the kit none of this is written by hand:

```rust
let app = App::new("myapp", env!("CARGO_PKG_VERSION"), 2750) // a local port of the app's own
    .data_hub()                                          // only reads topics of the device
    .data_hub_topic("com.example.myapp.state.v1", &[])   // a topic of its own, read by no other app
    .data_hub_topic("com.example.myapp.seen.v1", &["otherapp"]); // other apps that may read it, by app name
```

and `"minOs": "12.11"` in `acap.json`. The build stops with a sentence when `minOs` is lower. What
the build writes for the last line:

```json
"resources": {
  "deviceDataHub": {
    "enabled": true,
    "accessControlList": [
      { "topics": ["com.example.myapp.seen.v1"], "usernames": ["acap-myapp"], "operations": ["all"] },
      { "topics": ["com.example.myapp.seen.v1"], "usernames": ["acap-otherapp"], "operations": ["read"] }
    ]
  }
}
```

- Operations seen in Axis' examples: `all` and `read`. The full list is not documented.
- An app that only reads topics of the device needs no list: `enabled` alone was enough to read
  every `com.axis.` topic in section 4 (measured).
- The schema also knows `deviceDataHub_beta2`. The kit does not use it.

## 2. Topic names

- Axis: a domain turned round with at least two parts, then at least one part for the topic, and a
  major version at the end: `com.example.myapp.state.v1`. Names that start with `com.axis` and the
  wildcards `+` and `#` are not allowed in a manifest.
- The kit (`App::data_hub_topic`) checks less than Axis asks: at least three parts, not
  `com.axis.`, no `+` or `#`. It does not ask for a version at the end, because the device
  does not either (next line). Keep to the form Axis gives anyway.
- Measured: `com.example.akhub.said.v1` works. microapp uses `acap.microservices.topic1` on the
  same OS, so the device does not insist on a real domain.
- Measured: an app gets exactly the topics its manifest names. Making `com.example.akhub.other.v1`,
  which the manifest did not name, was refused: `[AUTHORIZATION_FAILED] User 'acap-akhub' is not
  allowed to perform this action` (code 23). A name cannot be invented at run time.
- A topic stays when the app that made it stops, restarts or is installed again (measured). So an
  app makes its topic with `hub.ensure(..)` at every start, and a changed definition needs
  `hub.delete_topic(..)` first.

## 3. The definition of a topic

Measured: the device takes two forms and refuses anything between them with `[INV_PARAMS] Request
is invalid: ... is not valid under any of the schemas listed in the 'anyOf' keyword` (code 0).

Form 1, the one of Axis' example app and of `Topic` in the crate. All four of `topic_name`,
`description`, `version`, `data_schema` are needed (leaving out any one was refused); `keys` and
`qos` may follow:

```json
{
  "topic_name": "com.example.myapp.state.v1",
  "description": "What the app sees",
  "version": "1.0.0",
  "data_schema": { "type": "object", "properties": { "people": { "type": "integer" } } },
  "keys": [{ "name": "channel", "type": "integer" }],
  "qos": { "durability": "CACHED", "max_instances": 4, "max_samples": 3 }
}
```

Form 2, the one of Axis' documentation: `topic_name`, `maturity` (`alpha`, `beta`, `released`,
`deprecated`), `reach` (`internal`, `selected`, `public`), `exposure` (`internal`, `external`),
`description`, `dataSchema` (an address of a schema, may be empty), `keys`, `qos`. It was taken
with all of them; with only the first five it was refused.

| Field | Values | Measured |
| --- | --- | --- |
| `keys[].type` | `integer`, `string` | both seen on topics of the device; `integer` made by the app |
| `qos.durability` | `VOLATILE`, `CACHED`, `PERSISTENT`, in capitals | `transient` (as Axis' page writes it) is refused; `PERSISTENT` answers "Persistent durability is not yet supported" |
| `qos.max_instances` | 0 for a topic without keys, up to 512 (Axis) | 4 and 2 made; topics of the device use 2, 8, 32 |
| `qos.max_samples` | 1 to 128 (Axis), only with `CACHED` | 3 and 2 made |
| `qos.ordering` | `RECEPTION_TS` (the default), `SOURCE_TS` | `SOURCE_TS` made |

What the device gives back for a topic (`hub.topic(name)`) is always the second form, without the
name, and with two more fields. The one made with form 1 above read:

```json
{"dataSchema":"","description":"trial","exposure":"internal","keys":[{"name":"channel","type":"integer"}],"maturity":"alpha","qos":{"durability":"CACHED","durability2":"transient","max_instances":4,"max_samples":3,"ordering":"RECEPTION_TS","ttl":0},"reach":"internal"}
```

So `data_schema` and `version` are not kept, a topic made with form 1 is `alpha`, `internal`,
`internal`, and a topic without `qos` is `VOLATILE` with no instances.

In Rust:

```rust
hub.ensure(&Topic::new("com.example.myapp.state.v1", "What the app sees")
    .schema(r#"{"type":"object"}"#)
    .key_whole("channel")   // a topic with keys has instances
    .keep(3))?;             // CACHED with 3 samples per instance; without it VOLATILE
```

## 4. The topics of the device

All 18 the dev camera listed besides the app's own (measured; another model or OS has others, so
list them with `hub.topics()` before relying on one). "Kept" means a subscriber that asks for
`from_oldest()` gets the last sample at once.

| Topic | Keys | Kept | Data, as heard |
| --- | --- | --- | --- |
| `com.axis.device.cpu.utilization.v1` | none | 1 | `{"core_utilization":[12,10,12,11],"load_average":[0.38,0.6,0.77],"number_of_cores":4,"total_utilization":11}`, about once a second |
| `com.axis.device.memory.utilization.v1` | none | 1 | `{"mem_available_KiB":108496,"mem_total_KiB":584516,"mem_used_KiB":476020,"mem_used_pct":81,"swap_total_KiB":102396,"swap_used_KiB":101844,"swap_used_pct":99}`, about once a second |
| `com.axis.device.boot.info.v1` | none | 1 | `{"boot_count":551,"reboot_count":99,"reboot_reason":"crash"}` |
| `com.axis.device.flash.status.v1` | `area` (string): `rootfs`, `mnt_flash`, `mnt_persistent` | 1 | `{"area":"mnt_flash","flash_available":1206104064,"flash_total":1618112512,"flash_used":412008448,"flash_used_pct":25,"flash_wear_level":-1}` |
| `com.axis.device.sdcard.status.v1` | `slot` (string): `SD_DISK` | 1 | `{"available":true,"sd_total":...,"sd_used":11518291968,"sd_used_pct":9,"sd_wear_level":-1,"slot":"SD_DISK"}` |
| `com.axis.device.uptime.v1` | none | no | `{"total_uptime":70765981,"uptime":36302}`, once a second |
| `com.axis.device.stream.status.v1` | none | no | `{"streams":[{"format":"h264","framerate":50.0,"id":"0x03f0","identity":"monolith","resolution":"1920x1080"}, ...]}`, once a second |
| `com.axis.device.stream.count.v1` | none | no | `{"jpeg":0,"mediacgi":0,"rtp":0,"total":0}`, once a second |
| `com.axis.scene.frame.v1` | `channel_id` (integer) | no | `{"channel_id":1,"timestamp":"2026-12-05T16:46:41.261387Z"}` with nothing in view, about every two seconds; detections are added when there are any |
| `com.axis.scene.object_track.v1` | `channel_id` (integer) | no | nothing in five seconds of an empty scene. Axis' example gives `channel_id`, `classes`, `duration`, `start_time`, `end_time`, `id`, `image`, `parts`, `path` |
| `com.axis.scene.object_snapshot.v1` | `channel_id` (integer) | no | not listened to |
| `com.axis.team_internal.scene.frame.v1` | `channel_id` (integer) | no | not listened to; the name says it is not for apps |
| `com.axis.objectanalytics.motion_in_area` | none | no | nothing while no scenario of AXIS Object Analytics alarms |
| `com.axis.objectanalytics.object_in_area` | none | no | the same |
| `mdb.com.axis.analytics_scene_description.v0.beta` | `source` (string): `1` | no | `{"data":"<base64 of a JSON text>","source":"1","timestamp":{"tv_nsec":...,"tv_sec":...}}`: the old Message Broker topic, carried over |
| `mdb.analytics_scene_description` | `source` (string) | no | not listened to |
| `mdb.com.axis.consolidated_track.v1.beta` | `source` (string) | no | not listened to |
| `mdb.com.axis.video_object_detection.time.analyzing.v1` | `source` (string): `0` | no | not listened to |

- The `com.axis.device.` topics with a `dataSchema` name it as an address below
  `http://schemas.axis.com/vapix/schemas/device-resource/`; the definition says `reach: public`.
- Every `com.axis.` topic of the dev camera says `maturity: alpha`, also those with `v1` in the
  name. Axis' page names `com.axis.scene.object_track.v1` as the public one for object tracks and
  `com.axis.scene.frame.v1` as the one for frames.
- The data of a topic with keys holds the keys too (`area`, `slot`, `channel_id` above).
- For new work use the `com.axis.scene.` topics, not the `mdb.` ones: those exist for apps written
  against the Message Broker.

## 5. Writing

```rust
let hub = Hub::connect("myapp")?;
hub.ensure(&Topic::new(TOPIC, "What the app sees"))?;
let writer = hub.writer("state", TOPIC)?;
writer.write(None, r#"{"people":3}"#, None)?;
```

Measured:

- Data must be a JSON object. A number (`7`) was taken without an error and never arrived, and it
  still took one of the kept places. `Writer::write` refuses anything that is not an object. Text
  that is not JSON is refused by the library ("Invalid JSON string provided").
- A topic with keys: make the instance first, `writer.create_instance(&keys, info, true)`.
  Writing before that: `[INVALID_INSTANCE] This instance does not exist` (code 16). Making it
  twice: `[INSTANCE_EXISTS]` (code 19); `ensure_instance` takes care of that.
- Writing to a topic with keys and `None` for the keys: `[INVALID_DATA] Expected topic_data to
  include channel` (code 15). So the device takes the keys from the call or from the data.
- A topic without keys: `create_instance` and `instances` answer `[INSTANCES_NOT_SUPPORTED]` (code
  20). `Hub::instances` gives an empty list then.
- `info` of an instance is handed back as a JSON text of its own: `"{\"name\":\"one\"}"` came back
  with the quotes escaped once more, and an instance made without it reads `null`.
- With `CACHED` and `max_samples` 3, five writes left the last ones for a later subscriber; with 2
  one fewer. Kept samples come with `historical: true`.
- `register_production(None)` gave a number; `wanted(id)` was `false` with no subscriber and `true`
  half a second after one subscribed. Use it to skip work nobody reads:
  `writer.on_wanted(|id, wanted| ..)`.
- Sample numbers (`Sample::id`) count up across all topics of the hub, not per topic.

## 6. Reading

```rust
let reader = hub.subscriber("tracks")?;
reader.on_data(|sample| { /* copy it, return */ });
reader.subscribe(&Subscription::to("com.axis.scene.object_track.v1"))?;
```

Measured:

- Every filter needs a topic name: an expression alone answers "At least one topic filter must be
  provided." (code 0).
- A topic and an expression in one filter narrow each other: with `.n > 3` on the app's topic,
  writes of `n` 1 to 5 delivered 4 and 5 only. Operators (from the header): `()`, `==`, `!=`, `>`,
  `>=`, `<=`, `<`, `and`, `or`, `not`, `has()`; fields are written `.field.subfield`.
- A subscription to a topic with keys and no instance in the filter gets every instance.
- `from_oldest()` on a `CACHED` topic gives the kept samples first, marked `historical`; on a
  `VOLATILE` topic it gives nothing extra.
- The app hears what it writes itself.
- Dropping the `Subscriber` destroys it (`dh_subscriber_destroy`), which ends its subscription.

Listeners run on threads of the library (Axis: keep them light, do not block, copy what is needed
for later). `dh_client_destroy` waits until running listeners have returned, so the last `Hub`,
`Writer` and `Subscriber` must not be dropped inside a listener.

## 7. Errors

`Refused { code, message, sentence }`. `message` is the device's own text and usually says exactly
what was wrong. Codes (`DHErrorCode`):

| Code | Name | When (measured where it says so) |
| --- | --- | --- |
| 0 | INVALID_PARAMS | a definition the device does not take; a subscription without a topic; text that is not JSON (all measured) |
| 1 | DATA_TOO_BIG | |
| 2 | NOT_CONNECTED | |
| 3 | ALREADY_CONNECTED | |
| 4 | UNKNOWN | |
| 5 | INTERNAL | |
| 6 | INVALID_ID | |
| 7 | INVALID_TOPIC | reading or deleting a topic that is not there (measured): `Refused::no_topic()` |
| 8 | NOT_INITIALIZED | the crate uses it when the library is not on the device |
| 9, 10 | MAX_CLIENTS, MAX_CONNECTIONS | |
| 11 | AUTHENTICATION_FAILED | `Refused::not_allowed()` |
| 12 | TOPIC_EXISTS | `Refused::exists()` |
| 13 | MAX_TOPIC | |
| 14 | CONNECTION_ERROR | |
| 15 | INVALID_DATA | data of a topic with keys without the keys (measured) |
| 16 | INVALID_INSTANCE | writing before the instance was made (measured) |
| 17 | INVALID_KEYS | |
| 18 | INVALID_SUBSCRIPTION | |
| 19 | INSTANCE_EXISTS | making an instance twice (measured): `Refused::exists()` |
| 20 | INSTANCES_NOT_SUPPORTED | instances on a topic without keys (measured) |
| 21, 22 | MAX_INSTANCES, MAX_SUBSCRIPTIONS | |
| 23 | AUTHORIZATION_FAILED | a topic the manifest does not name (measured): `Refused::not_allowed()` |
| 24, 25 | MAX_PRODUCTIONS, INVALID_PRODUCTION | |
| 26 | INVALID_REQUEST | |
| 27 | CREDENTIAL_ERROR | `Refused::not_allowed()` |

## 8. On a PC

`Hub::stand_in("myapp")` is a hub in memory with the same rules as measured above (what a
definition needs, instances before data, a topic in every filter, kept samples). The example falls
back to it when the library is missing and says so in `api/view/info`. `hub.stand_in_beside("other")`
is a second client of the same stand-in, as a second app would be. Expressions are not worked out
there: they let everything through.

What the stand-in does like the device, since these were found missing: a topic that starts with
`com.axis.` cannot be made (code 23); `Hub::stand_in_allowing("myapp", &["com.example.myapp.state.v1"])`
also refuses every topic the list does not name, as the device does with what the manifest does
not name, so use it with the names given to `App::data_hub_topic`; a writer with a production
hears through `on_wanted` when a subscriber comes and when the last one goes.

What differs: a listener runs on the thread that wrote or subscribed, before that call returns.
On the device it runs on a thread of the library. A listener may call the hub, a writer or
another subscriber in both.

### Listeners and what they hold

- A listener that keeps a copy of its own `Subscriber`, `Writer` (for `on_wanted`) or `Hub`
  (for `on_connection`, and the hub of its subscriber) holds itself: nothing is ever freed and the
  subscription never ends. Keep a channel, a flag or another object instead.
- `on_connection`: only note the state. `connect` and `reconnect` hold the client while the
  library calls the listener, so asking the hub from inside it waits for itself.
- `on_instance` gets the keys of an instance for the topics its subscription names: their key
  names are read when `subscribe` is called. A topic made after that, or one that only an
  expression lets through, comes with empty keys until `Hub::instances(topic)` was asked once.
- When a writer or subscriber is dropped while one of its listeners still runs on the
  library's thread, the listener ends safely: what it points to is kept until the hub's last
  copy is dropped. The headers do not say that destroying a writer or subscriber waits for its
  listeners (they say so for the client only), so the kit does not rely on it. **Not tried** on
  the device: dropping in the middle of a stream of data.

## 9. The library

`libdevice-data-hub-client-c.so.0`, headers `datahub/common.h`, `client.h`, `writer.h`,
`subscriber.h` of ACAP Native SDK 12.11.0. `crates/acapkit-datahub/src/sys.rs` declares every
function of the four headers. Rules the headers state:

- Every object is a pointer the caller does not look into. What a `dh_*_create*` or
  `dh_client_get_*` call returns is the caller's to destroy; strings and objects read from another
  object belong to that object.
- A failing call puts a `DHError` into its last parameter, the caller's to destroy.
- Listeners run on threads of the library. No GLib loop is needed. A sample is valid only inside
  the listener.
- Disconnecting makes every writer and subscription of the client useless.

The headers do not say whether one client may be called from several threads at once. The crate
lets one call at a time through per client, writer and subscriber.

## 10. Not tried

- Two apps: one writing, the other reading with `operations: ["read"]`. The access list for it is
  written as Axis' example has it.
- A device older than AXIS OS 12.11, another chip, and AXIS OS 13.
- The limits: how many topics, clients, subscriptions and productions, and how large one piece of
  data may be. The codes for them exist (1, 9, 10, 13, 21, 22, 24).
- Topic and instance updates (`on_topic`, `on_instance`) on the camera; they are tested on the
  stand-in only.
- `com.axis.scene.object_track.v1` with something moving in the picture.
- A lost connection and `reconnect()`.
