# Events

How the four projects declare, send, receive and list events of an Axis camera.
Sources: microapp (`crates/host/src/packages/event.rs`, general binding with subscribe),
interstream (`crates/acap/src/events.rs`, declare and send with source keys and nice names),
microapp `stdlib/vapix.js` and NAVE `backend/rules.go` (listing through the event web service).
Symbol tables of `libaxevent.so.1` are in native-libraries.md; calling the camera's HTTP API is in
vapix-inside-app.md.

## 1. The model

- An event is a set of keys with values (a "key/value set"). A key has a name and optionally a
  namespace. In microapp a key is written as one string: `"tnsaxis:topic1"` is the key `topic1` in
  the namespace `tnsaxis`, `"port"` has no namespace; the string is cut at the first colon
  (microapp/crates/host/src/packages/event.rs:164-170).
- The keys `topic0`, `topic1`, ... say what kind of event it is; every other key carries a value
  (microapp/crates/host/src/packages/event.rs:172-175).
- Namespaces seen: `tns1` (ONVIF, `http://www.onvif.org/ver10/topics`) and `tnsaxis` (Axis,
  `http://www.axis.com/2009/event/topics`) (cameravms/backend/rules.go:25-26, 92-99).
- A topic is written as a path with each level's own prefix: `tns1:Device/tnsaxis:IO/VirtualInput`
  equals the filter `{ "tns1:topic0": "Device", "tnsaxis:topic1": "IO", "tnsaxis:topic2":
  "VirtualInput" }` (microapp/tests/std-overlays.js:130-131).
- An app's own events sit under `tnsaxis:topic0 = CameraApplicationPlatform`, with `topic1` the
  app's own name (interstream/crates/acap/src/events.rs:139-141,
  microapp/wit/deps/event/event.wit:44, microapp/examples/event/send-and-receive.js:2).
- Stateful versus stateless: a stateless event is something that happens (a pulse); a stateful
  one (a "property") is a state that stays until the next event changes it
  (microapp/wit/deps/event/event.wit:45-46). A subscription to a state gets the current state as
  its first event, without anything being triggered (microapp/wit/deps/event/event.wit:74-75,
  microapp/tests/event.js:69-76).
- Source versus data: a source key says which instance the event is about (which port, which
  button); a data key carries the value (interstream/crates/acap/src/events.rs:6-8, 157-162).

## 2. Value types

`AXEventValueType` as used: `INT = 0`, `BOOL = 1`, `DOUBLE = 2`, `STRING = 3`
(microapp/crates/host/src/packages/event.rs:197-201; interstream/crates/acap/src/events.rs:26-29
has 0, 1 and 3).

`ax_event_key_value_set_add_key_value(set, key, namespace, value, type, error)`: the library
copies the value during the call. Text is passed as the string pointer itself, every other type
as a pointer to the value, and "no value" is a null pointer with type STRING
(microapp/crates/host/src/packages/event.rs:350-372). The namespace is a null pointer for a key
without one (microapp/crates/host/src/packages/event.rs:278-280).

How microapp picks the type from a script value (microapp/crates/host/src/packages/event.rs:352-371):

| Script value | Type |
| --- | --- |
| text | STRING |
| true / false | BOOL (as `c_int` 0 or 1) |
| whole number that fits `c_int` | INT |
| any other number | DOUBLE |
| null | null pointer, STRING |

A key that was declared with a fraction (start value 0.5) is remembered as a double, so a later
whole value for it (2) is still sent as DOUBLE (`Declaration.doubles`,
microapp/crates/host/src/packages/event.rs:252-253, 362, 477). The test declares `ratio: 0.5` and
sends `ratio: 2` (microapp/tests/event.js:7, 20).

Reading a value back: `ax_event_key_value_set_get_value_type` first, then the typed getter
(`get_integer`, `get_boolean`, `get_double`, `get_string`). A failing `get_value_type` means the
event does not have the key; its GError must be freed. The string of `get_string` is a copy the
caller frees. A type outside the four (an XML element item) is skipped
(microapp/crates/host/src/packages/event.rs:385-422).

## 3. Set-up

- The library needs the GLib main loop for its callbacks: call the shared `main_loop()` before
  `ax_event_handler_new()` (microapp/crates/host/src/packages/event.rs:303-304, 334;
  interstream/crates/acap/src/events.rs:127-129).
- One handler for the whole process, never freed (microapp/crates/host/src/packages/event.rs:238,
  338). `ax_event_handler.h` says the handler functions are thread safe; key/value sets are not,
  so each set is made, used and freed inside one call on one thread
  (microapp/crates/host/src/packages/event.rs:232-235).
- Callbacks get a number as user data, never a pointer, so a late callback of a released
  subscription finds nothing (microapp/crates/host/src/packages/event.rs:8-9, 437-439;
  interstream/crates/acap/src/events.rs:67-72).
- Never hold your own table lock during a call into the library: the library may be inside a
  callback that wants the same lock (microapp/crates/host/src/packages/event.rs:470-471).
- No manifest entry is needed for axevent (interstream/SPEC.md:433).

## 4. Declare

Call: `ax_event_handler_declare(handler, set, stateless, &declaration, on_declared, user_data,
&error)`, returning 0 on failure with a GError
(microapp/crates/host/src/packages/event.rs:220, 489; interstream/crates/acap/src/events.rs:42, 168).

The set holds the topic keys plus every other key with its type and start value.

microapp (general, microapp/crates/host/src/packages/event.rs:475-498):

- every key that is not a topic is marked as data with `ax_event_key_value_set_mark_as_data`;
- no source marking and no nice names;
- the id handed to the script is the module's own number, not the library's handle (line 242-243).

interstream (fixed to its buttons, interstream/crates/acap/src/events.rs:137-175):

```
topic0 (tnsaxis) = "CameraApplicationPlatform"
topic1 (tnsaxis) = "InterStream"
topic2 (tnsaxis) = "Pressed" (pulse) | "Switch" (toggle)
button (no namespace, STRING) = <id>          marked as source
count  (INT)  for a pulse  | active (BOOL) for a toggle     marked as data
```

- `ax_event_key_value_set_mark_as_source(set, "button", NULL, &e)` and
  `ax_event_key_value_set_mark_as_data(set, "count" | "active", NULL, &e)` (lines 157-162).
- Nice names: `ax_event_key_value_set_add_nice_names(set, key, namespace, key_nice_name,
  value_nice_name, error)`; either name may be null (lines 39, 114-120). Used as: topic1 value
  "Interactive Stream"; topic2 value "Button pressed" or "Button switch"; key `button` named
  "Button" with the value named after the button's label; data key named "Presses" or "On"
  (lines 163-166). A failure of a nice name is ignored on purpose: it only helps a person read the
  list (line 118).
- The stateless flag is 1 for a pulse and 0 for a toggle (line 168).
- One declaration per button, so each button can be picked on its own in a rule of the camera
  (lines 4-5; interstream/SPEC.md:354).

Disagreement inside interstream: SPEC.md says toggles use `ax_event_handler_declare2` "with the
name of the stateful property" (interstream/SPEC.md:351-352, 464). The code uses
`ax_event_handler_declare` with stateless 0 and does not look up `declare2`
(interstream/crates/acap/src/events.rs:31-46, 168). What `declare2` would change was not tested.

The declaration is not usable at once. "The device registers the declaration a moment later; an
event sent before that is lost" (microapp/crates/host/src/packages/event.rs:103). The
`on_declared(declaration, user_data)` callback, on the GLib thread, says when it is registered:

- microapp: `declare` blocks until the callback came, in 5 ms steps, for at most 5 s or the run's
  remaining time; on a timeout it undeclares and returns "The device did not register the event in
  time" (microapp/crates/host/src/packages/event.rs:26, 104-113, 456-461).
- interstream: `send` waits for the callback in 10 ms steps, at most 3 s, then fails with "the
  device has not registered the event yet" (interstream/crates/acap/src/events.rs:199-206).

Undeclare: `ax_event_handler_undeclare(handler, declaration, &error)`
(microapp/crates/host/src/packages/event.rs:504-514). When interstream's buttons change, it
takes back all declarations and declares anew (interstream/crates/acap/src/events.rs:252-259).

## 5. Send

```
event = ax_event_new2(set, NULL)        // NULL time stamp: the library sets the current time
ax_event_handler_send_event(handler, declaration, event, &error)
ax_event_free(event)                    // the event has its own copy of the set
```
(microapp/crates/host/src/packages/event.rs:516-537; interstream/crates/acap/src/events.rs:207-221)

What goes into the set differs:

- microapp sends only the keys that changed; topic keys are not repeated
  (microapp/wit/deps/event/event.wit:54, microapp/crates/host/src/packages/event.rs:522).
  Example: `event.send(id, { count: 3 })`.
- interstream sends the full set again: the three topics, `button` and the data key
  (interstream/crates/acap/src/events.rs:137-148, 208).

Both were run on a camera: microapp's test receives its own partial event with all values and the
topic (microapp/tests/event.js:18-25); interstream counted 150 presses, each exactly one event
(interstream/docs/poc-results.md:45).

Rules:

- A stateful event says its state once right after declaring
  (interstream/crates/acap/src/events.rs:260-265). interstream keeps toggle states in
  `localdata/state.json` so the state sent at start survives a restart (interstream/SPEC.md:365).
- Send a state only when it changes (microapp/docs/guide.md:113-115).
- Sending has a thread of its own in interstream, fed through an `mpsc` channel, so the render
  thread never waits for the event system (interstream/crates/acap/src/events.rs:10, 238-283).
  Results are counted in `STATE { error, sent, failed, last_error }` for the status route (lines
  226-235).

Model for a state other apps and rules can use (microapp/examples/event/daybreak.js:58-60):

```js
const topic = { "tnsaxis:topic0": "CameraApplicationPlatform", "tnsaxis:topic1": settings.eventName };
const [declared, declareErr] = event.declare({ ...topic, active: false }, false);
```

## 6. Subscribe

Call: `ax_event_handler_subscribe(handler, filter_set, &subscription, on_event, user_data,
&error)` (microapp/crates/host/src/packages/event.rs:223, 547).

The filter is a key/value set:

- An event matches when it has every key of the filter with the same value.
- A key with a null value (null pointer, type STRING) matches any value.
- A key the event does not have means nothing ever matches, and there is no error: the caller
  just waits (microapp/wit/deps/event/event.wit:68-72). This cost time: an agent copied `active`
  from the virtual input example onto an Object Analytics event (microapp/CLAUDE.md:206-208). Look
  the event's keys up first (section 8).

Example filter (microapp/wit/deps/event/event.wit:80):

```js
{ "tns1:topic0": "Device", "tnsaxis:topic1": "IO", "tnsaxis:topic2": "VirtualInput", port: 1, active: null }
```

A value filter works on the camera: a subscription with `count: 2` gets only the event with
count 2 (microapp/tests/event.js:28-36).

Timing:

- Put the subscription in your own table before calling the library: the first event can come
  during the call (microapp/crates/host/src/packages/event.rs:543-544).
- After the call the subscription is not active at once and the library does not say when it is.
  Measured on AXIS OS 12: 7 to 12 ms. An event sent before that is missed. microapp sleeps a fixed
  100 ms in `subscribe` (microapp/crates/host/src/packages/event.rs:23-24, 555-558).

The callback `on_event(subscription, event, user_data)`
(microapp/crates/host/src/packages/event.rs:436-453):

- runs on the GLib main loop thread;
- the receiver frees the event with `ax_event_free`;
- microapp copies only the keys named in the filter out of the event
  (`ax_event_get_key_value_set`, then section 2), so name a key with null to read a value you do
  not filter on (microapp/wit/deps/event/event.wit:69-70);
- the copy goes into a queue per subscription of at most 100 events; when full the oldest is
  dropped (microapp/crates/host/src/packages/event.rs:19-20, 444-447); a condvar wakes the waiter.

Time stamp: `ax_event_get_time_stamp2(event)` gives a `GDateTime` that belongs to the event
(`ax_event_free` releases it). Milliseconds since 1970 =
`g_date_time_to_unix(t) * 1000 + g_date_time_get_microsecond(t) / 1000`; a null stamp falls back
to the current time (microapp/crates/host/src/packages/event.rs:423-426).

Waiting: `take(sub, wait)` waits on the condvar; the script-facing `wait` loops in 50 ms steps so
a stop is noticed (microapp/crates/host/src/packages/event.rs:21-22, 140-155, 562-576).

Unsubscribe: use `ax_event_handler_unsubscribe_and_notify(handler, subscription, callback,
user_data, &error)`, not `ax_event_handler_unsubscribe`: the plain call blocks on the main loop,
which another thread runs (microapp/crates/host/src/packages/event.rs:327, 578-589). The callback
`(subscription, user_data, GError*)` owns and frees the error (lines 195, 463-468).

Limits in microapp: 16 declarations and 16 subscriptions per run, all released when the run ends
(`Scope`, microapp/crates/host/src/packages/event.rs:51-75, 98-100, 132-134).

## 7. The stand-in on a PC

`open(dev = true)` returns `Fake`: events in memory. A sent event reaches the subscriptions of the
same process whose filter it matches; there are no device events. The event is the declared keys
with the sent values in place of the start values; sending a key that was not declared is an
error with code 1; matching follows section 6; the queue limit is the same
(microapp/crates/host/src/packages/event.rs:592-696).

## 8. Listing the camera's events: GetEventInstances

axevent has no list call in these projects. Both microapp and NAVE ask the event web service.

### Request

`POST /vapix/services` on the camera, as an administrator (inside an app: see
vapix-inside-app.md).

microapp (microapp/stdlib/vapix.js:269-270):

```
Content-Type: application/soap+xml; action=http://www.axis.com/vapix/ws/event1/GetEventInstances

<?xml version="1.0" encoding="utf-8"?><s:Envelope xmlns:s="http://www.w3.org/2003/05/soap-envelope"><s:Body><GetEventInstances xmlns="http://www.axis.com/vapix/ws/event1"/></s:Body></s:Envelope>
```

NAVE (cameravms/backend/rules.go:33-35, 80):

```
Content-Type: application/soap+xml; charset=utf-8

<?xml version="1.0" encoding="UTF-8"?><soap:Envelope xmlns:soap="http://www.w3.org/2003/05/soap-envelope"><soap:Body><aev:GetEventInstances xmlns:aev="http://www.axis.com/vapix/ws/event1"/></soap:Body></soap:Envelope>
```

The two differ in the content type: microapp adds `action=...`, NAVE sends none. Both forms are in
use against cameras. A status other than 200 carries a SOAP fault; NAVE reads
`Body>Fault>Reason>Text` (cameravms/backend/rules.go:44-53). NAVE caps the answer at 32 MB (line
40); microapp's vapix package caps every answer at 4 MB (vapix-inside-app.md).

### Answer

Shape, from NAVE's test fixture (cameravms/backend/backend_test.go:23-28):

```xml
<SOAP-ENV:Envelope xmlns:SOAP-ENV="http://www.w3.org/2003/05/soap-envelope"
    xmlns:aev="http://www.axis.com/vapix/ws/event1" xmlns:wstop="http://docs.oasis-open.org/wsn/t-1"
    xmlns:tns1="http://www.onvif.org/ver10/topics" xmlns:tnsaxis="http://www.axis.com/2009/event/topics">
 <SOAP-ENV:Body><aev:GetEventInstancesResponse><wstop:TopicSet>
  <tns1:Device aev:NiceName="Device"><tnsaxis:IO aev:NiceName="I/O">
   <Port wstop:topic="true" aev:NiceName="Digital input port">
    <aev:MessageInstance aev:isProperty="true">
     <aev:SourceInstance><aev:SimpleItemInstance Type="xsd:int" Name="port"/></aev:SourceInstance>
     <aev:DataInstance><aev:SimpleItemInstance Type="xsd:boolean" Name="state"/></aev:DataInstance>
    </aev:MessageInstance>
   </Port></tnsaxis:IO></tns1:Device>
  <tns1:RuleEngine><tnsaxis:Counter wstop:topic="true"><aev:MessageInstance>
    <aev:DataInstance><aev:SimpleItemInstance Type="xsd:int" Name="count"/></aev:DataInstance>
  </aev:MessageInstance></tnsaxis:Counter></tns1:RuleEngine>
 </wstop:TopicSet></aev:GetEventInstancesResponse></SOAP-ENV:Body></SOAP-ENV:Envelope>
```

This fixture was written by hand for the test; it is not a capture of a camera.

Measured on the dev camera (AXIS OS 12, December 2026, `examples/events` of acapkit): the request
in microapp's form (with `action=`) is answered with 200 through the service account on
`127.0.0.12`, and the answer has the shape above. That camera lists 54 events that are not
application data. 35 are marked `aev:isProperty`, 29 carry a boolean data item. The 6 that are a
property without a boolean carry their state as a string or another type, for example
`tns1:Device/Trigger/Relay` (`LogicalState`), `tns1:Device/tnsaxis:Light/Status` (`state`, a string)
and `tnsaxis:Storage/RecorderStatus` (`status`, a string). No event has a boolean data item without
being a property. Possible values (`aev:Value`) come in no order.

Also measured there with `examples/events`: an event declared with `ax_event_handler_declare` and
stateless = 0 whose data key was marked with `ax_event_key_value_set_mark_as_data` is listed with
`aev:isProperty="true"` and that key with `isPropertyState="true"`. A subscription to it gets the
current state at once. A stateless one is listed without either mark. An event sent by the app
reaches a subscription of the same app; the time between the send call and the arrival was not
measured.

How to read it:

- Every element under `TopicSet` down to a `MessageInstance` is one topic level. The element name
  is the level, with or without a prefix. A level without a prefix (`VMD`, `Port`) belongs to the
  namespace of the level above for the purpose of a filter; microapp starts with `tns1` and
  carries the last seen prefix forward (microapp/stdlib/vapix.js:310-315).
- `aev:NiceName` on a level is the name the camera's pages use
  (microapp/stdlib/vapix.js:319; cameravms/backend/rules.go:157).
- `wstop:topic="true"` marks a level that is a topic. NAVE only lists an event whose last level has
  it (cameravms/backend/rules.go:123, 157).
- `aev:MessageInstance` ends the topic. `aev:isProperty="true"` on it means a state
  (microapp/stdlib/vapix.js:316). `isApplicationData="true"` on it: NAVE leaves such events out
  (cameravms/backend/rules.go:160, 163, 181).
- `aev:SourceInstance` and `aev:DataInstance` hold `aev:SimpleItemInstance` elements with `Name`
  and `Type` (`xsd:int`, `xsd:boolean`, ...); microapp strips `xsd:`
  (microapp/stdlib/vapix.js:298). A `SimpleItemInstance` can have `Value` children listing what
  the key can be, for example the ports of an input (microapp/stdlib/vapix.js:59, 301).
- Attribute values are XML-escaped; undo `&lt; &gt; &quot; &apos; &amp;`
  (microapp/stdlib/vapix.js:275).

### What microapp makes of it

`events(search)` walks the tags with one regular expression, no XML parser
(microapp/stdlib/vapix.js:267-325). Result per event:

```js
{ topic: "tns1:Device/tnsaxis:IO/VirtualInput",
  name: "<NiceName of the last level, or its local name>",
  state: true,                                   // aev:isProperty="true"
  keys: [ { name: "port", type: "int", values: ["1", "2"] }, { name: "active", type: "boolean", values: [] } ],
  filter: { "tns1:topic0": "Device", "tnsaxis:topic1": "IO", "tnsaxis:topic2": "VirtualInput", port: null, active: null } }
```

- `filter` is ready for `subscribe`: one `<ns>:topic<i>` per level and every item with null
  (microapp/stdlib/vapix.js:308-315, 300). The exact filter above is asserted in
  microapp/tests/std-overlays.js:131.
- Source and data items land in one `keys` list; they are not told apart
  (microapp/stdlib/vapix.js:297-300). The acapkit spec asks the kit to add that
  (acapkit/SPEC.md:225-226).
- `search` filters on topic and name, case ignored (microapp/stdlib/vapix.js:323-324).
- The attribute reader looks for the literal names `aev:isProperty` and `aev:NiceName`, so it
  depends on the camera using the prefix `aev` (microapp/stdlib/vapix.js:278, 316, 319).

### What NAVE makes of it

`parseEventInstances` uses a streaming XML decoder (cameravms/backend/rules.go:87-206). Result per
event: `condition { Label, Group, Topic, Item }`, published as
`Condition { id: <topic>, label, group, stateful }` (lines 59-76).

- Topic: the levels joined with `/`, each with its own prefix or none:
  `tnsaxis:CameraApplicationPlatform/VMD/Camera1ProfileANY`, `tns1:Device/tnsaxis:IO/Port`
  (lines 113-126; cameravms/backend/backend_test.go:201-203). The prefix comes from the element's
  namespace address, not from the prefix text in the document (lines 92-99, 151).
- Group: nice name of the first level, or its local name. Label: the nice names of the other
  levels joined with " · "; when there is only one level the label is that level (lines 131-135).
  Example: group `Device`, label "I/O · Digital input port".
- Two topics with the same group and label get the topic's last part added in brackets (lines
  194-204).
- Stateful: decided by the data, not by `aev:isProperty`. An event is stateful when its
  `DataInstance` has a `SimpleItemInstance` whose `Type` ends in `boolean`; `Item` is that item's
  name (`active`, `state`). An event without one is listed as stateless with `Item = ""` (lines
  159-166, 180-183). This differs from microapp, which trusts `aev:isProperty`
  (microapp/stdlib/vapix.js:316). Settled by a capture of the dev camera
  (December 2026): the camera itself declares the state. The data key that is the state carries
  `isPropertyState="true"` on its `SimpleItemInstance`. All 35 events with `aev:isProperty="true"`
  have exactly one such key and no other event has one, so the two rules agree whenever the state
  is a boolean. The state is a boolean in 29 events (as the owner expected: normally `active`),
  a string in 4, a double in 1 and `tt:RelayLogicalState` in 1. acapkit reads the marked key and
  falls back to a property's boolean data key only when no key is marked.
- Also from that capture: `isApplicationData="true"` sits on the topic's own element (for example
  `<Relay wstop:topic="true" isApplicationData="true" ...>`), not on `MessageInstance`; 8 of the 54
  events have it. A key can have its own `aev:NiceName` (`port` is "Port number").
- Sorted by group, then label (lines 188-193).

NAVE reads the list with each device refresh and again when the picker opens
(`GET api/admin/devices/{id}/conditions`, cameravms/backend/api.go:251-256, 364, 925-945),
because an app started later brings its own events.

## 9. Using a condition in a rule of the camera (NAVE)

NAVE's recording rules are the camera's own action rules; the app stores nothing
(cameravms/backend/rules.go:19-20, cameravms/CLAUDE.md:29). All calls are SOAP to
`/vapix/services` with the namespace `http://www.axis.com/vapix/ws/action1`
(cameravms/backend/rules.go:23). Full request bodies are in vapix-inside-app.md. What matters for
events:

- The trigger is a topic expression plus an optional message filter
  (cameravms/backend/rules.go:411-417):

```xml
<wsnt:TopicExpression Dialect="http://docs.oasis-open.org/wsn/t-1/TopicExpression/Concrete">tns1:Device/tnsaxis:IO/Port</wsnt:TopicExpression>
<wsnt:MessageContent Dialect="http://www.onvif.org/ver10/tev/messageContentFilter/ItemFilter">boolean(//SimpleItem[@Name="state" and @Value="1"])</wsnt:MessageContent>
```

  The `AddActionRule` element declares `xmlns:wsnt="http://docs.oasis-open.org/wsn/b-2"`,
  `xmlns:tns1` and `xmlns:tnsaxis` so the prefixes inside the topic text resolve (line 430).
- For a stateful condition the filter is `boolean(//SimpleItem[@Name="<item>" and @Value="1"])`
  with the boolean item found in section 8; a stateless condition has no filter (lines 346-349).
- "Record video" (template `com.axis.action.fixed.recording.storage`) puts the event in
  `aa:StartEvent`; "Record while the rule is active" (template
  `com.axis.action.unlimited.recording.storage`) puts it in `aa:Conditions>aa:Condition` and
  needs a stateful condition; a stateless one is refused with a sentence (lines 29-30, 327-329,
  423-429).
- A rule made in the camera's own pages can limit its trigger (one port, one schedule). When NAVE
  replaces a rule whose trigger is unchanged it keeps that rule's own filter and its other
  conditions (lines 330-362; cameravms/backend/backend_test.go:278 checks `@Name="port"` stays).
- Reading rules back: the trigger is `StartEvent>TopicExpression`, or the first condition when
  there is no start event (lines 208-219, 267-274).
- A topic that is no longer listed keeps a readable name in the UI (inv-ui cites
  `store.ts conditionOf`; not verified here).

## 10. Virtual inputs and ports

Virtual inputs are switches without hardware that rules can react to.

```
GET /axis-cgi/virtualinput/activate.cgi?schemaversion=1&port=<n>
GET /axis-cgi/virtualinput/deactivate.cgi?schemaversion=1&port=<n>
```

The answer is XML: `<StateChanged>true|false</StateChanged>` (false when the input was in that
state already), or `<ErrorCode>n</ErrorCode>` with `<ErrorDescription>` (microapp/stdlib/vapix.js:337-349).
Ports are "1 to 64 on most cameras" (line 330; the range is from a comment, not measured).

The event: topic `tns1:Device/tnsaxis:IO/VirtualInput`, keys `port` (number) and `active`
(boolean), a state (microapp/tests/std-overlays.js:130-131, microapp/tests/event.js:69-76,
microapp/examples/event/watch-virtual-input.js:4-10).

A digital input port: topic `tns1:Device/tnsaxis:IO/Port` with source `port` and data `state`
in NAVE's fixture (cameravms/backend/backend_test.go:25). Port listing and switching are HTTP
calls, see vapix-inside-app.md.

## 11. Topics seen in the sources

| Topic | Kind | Keys | Where |
| --- | --- | --- | --- |
| `tns1:Device/tnsaxis:IO/VirtualInput` | state | `port`, `active` | microapp/tests/std-overlays.js:130-131 (read from a camera by the test) |
| `tns1:Device/tnsaxis:IO/Port` | state | `port` (source), `state` | cameravms/backend/backend_test.go:25 (fixture) |
| `tnsaxis:CameraApplicationPlatform/VMD/Camera1ProfileANY` | state | `active` | cameravms/backend/backend_test.go:24 (fixture) |
| `tns1:RuleEngine/tnsaxis:Counter` | pulse | `count` | cameravms/backend/backend_test.go:26 (fixture) |
| `tnsaxis:CameraApplicationPlatform/ObjectAnalytics/Device1Scenario1` | state | not listed | cameravms/src/api/fake.ts:16 (fake data) |
| `tns1:UserAlarm/tnsaxis:Recurring/Interval` | state | not listed | cameravms/src/api/fake.ts:13 (fake data) |
| `tns1:UserAlarm/tnsaxis:Recurring/Pulse` | pulse | not listed | cameravms/src/api/fake.ts:14 (fake data) |
| `tns1:VideoSource/tnsaxis:Tampering` | pulse | not listed | cameravms/src/api/fake.ts:18 (fake data) |
| `tnsaxis:CameraApplicationPlatform/InterStream/Pressed` | pulse | `button` (source), `count` | interstream/crates/acap/src/events.rs:139-146 |
| `tnsaxis:CameraApplicationPlatform/InterStream/Switch` | state | `button` (source), `active` | interstream/crates/acap/src/events.rs:139-146 |
| `tnsaxis:CameraApplicationPlatform/<service name>` | either | the service's own | microapp/examples/event/daybreak.js:59, microapp/examples/http/heartbeat.js:28 |

Rows marked fixture or fake data show the form the author expects; their keys are not a capture
from a camera. Object Analytics events do not all have `active`: only a state does, an event that
just happens (a crossed line, a count) has other keys (microapp/docs/guide.md:61-64).

## 12. How interstream's events were checked

After declaring, the camera's list (GetEventInstances, asked from outside) showed "Interactive
Stream > Button pressed" with the buttons as source values and "Button switch"
(interstream/docs/poc-results.md:15-16). The rule editor itself was not opened and no rule
reacting to a button was set up (interstream/docs/poc-results.md:17, 29, 69). 150 presses in three
runs of 50 gave exactly one event each; the target of 1000 was not run
(interstream/docs/poc-results.md:45).

## 13. An event rule that calls an app (video_acap)

video_acap has no event code. A rule of the camera starts a clip with an HTTP request to the app
(video_acap/README.md:78-89):

1. In the camera's pages, System, Events: add a recipient of type HTTP with the address
   `http://127.0.0.1/local/videooverlay/api/play?file=<clip>&x=0.6&y=0.6&width=0.35&height=0.35`
   and the login of an administrator of the camera.
2. Add a rule with any condition and the action "Send notification through HTTP", method POST, to
   that recipient.

Such a request has no `Origin` header. video_acap's origin check lets a request without `Origin`
pass for that reason: "a script, the camera's own event rules" (video_acap/src/http.rs:221-229).
microapp refuses a request without `Origin` (microapp/crates/host/src/main.rs:339-341), so
this trick does not work there unchanged.

## 14. Checklist

- Start the GLib loop before `ax_event_handler_new`.
- Wait for `on_declared` before the first send, or the event is lost.
- Send a state once after declaring, then only on change.
- Mark the instance key as source and give nice names if a person will pick the event in the
  camera's rule editor.
- Build filters from GetEventInstances; a wrong key fails silently.
- Allow about 100 ms after subscribe before relying on it.
- Free the event in `on_event`; free strings and GErrors at once.
- Unsubscribe with `ax_event_handler_unsubscribe_and_notify`.

## Open questions

- `ax_event_handler_declare2` for stateful events (named in interstream's spec, unused in code).
- Whether a partial send (changed keys only) and a full send behave the same for consumers such as
  the rule engine and MQTT. Only axevent subscribers and GetEventInstances were checked.
- Whether marking a key as source changes matching in an axevent filter.
- The form of the answer on a real camera for `isApplicationData`, `isPropertyState` and `Value`
  lists (only fixtures and parser code were read).
- Whether GetEventInstances needs the `action=` part of the content type on any firmware.
