// The gallery: the design, and one page per component with every state and its description.
// The description tables come from each component's own `describe`, the same source as the docs.
import { all, setFake, icon, iconNames, toast, confirmDialog } from '../ui/kit.js';
import { esc } from '../ui/core/dom.js';
import { fakeEvents } from '../ui/fake/events.js';
import { fakeInfo } from '../ui/fake/info.js';
import { fakeSettings } from '../ui/fake/settings.js';
import { fakeLog } from '../ui/fake/log.js';
import { fakeFiles } from '../ui/fake/files.js';
import { fakePtz } from '../ui/fake/ptz.js';
import { fakeLicense } from '../ui/fake/license.js';

setFake(async (method, path, data) => (await fakeEvents(method, path, data)) ?? (await fakePtz(method, path)) ?? (await fakeInfo(method, path, data)) ?? (await fakeSettings(method, path, data)) ?? (await fakeLicense(method, path, data)) ?? (await fakeLog(method, path, data)) ?? fakeFiles(method, path, data));

// The states shown per tag. `html` is what an app would write; it is shown as code and run as is.
const RES = '<option value="2160">3840 x 2160</option><option value="1080">1920 x 1080</option><option value="720">1280 x 720</option><option value="480" disabled>640 x 480</option>';
const demos = {
  'ak-switch': [
    { title: 'Off, on, disabled', html: '<ak-switch>Record sound</ak-switch><ak-switch checked>Show the overlay</ak-switch><ak-switch checked disabled>Managed by the camera</ak-switch>' },
    { title: 'In a row', note: 'The row says what it is; the switch gets a label for screen readers.', html: '<div class="group grow"><div class="row"><span class="grow">Night mode</span><ak-switch label="Night mode" checked></ak-switch></div><div class="row"><span class="grow">Send statistics</span><ak-switch label="Send statistics"></ak-switch></div></div>' },
  ],
  'ak-check': [
    { title: 'Off, on, disabled', html: '<ak-check>Keep the file after sending</ak-check><ak-check checked>Include sound</ak-check><ak-check disabled>Not available</ak-check>' },
  ],
  'ak-seg': [
    { title: 'Chosen', note: 'Arrow keys move the choice; the thumb slides.', html: '<ak-seg value="h264" label="Codec"><option value="h264">H.264</option><option value="h265">H.265</option><option value="av1" disabled>AV1</option><option value="jpeg">MJPEG</option></ak-seg>' },
    { title: 'With icons, nothing chosen', html: '<ak-seg label="View"><option value="live" icon="play">Live</option><option value="chart" icon="chart">Figures</option><option value="set" icon="cog">Settings</option></ak-seg>' },
    { title: 'Compact, and disabled', html: '<ak-seg density="compact" value="b" label="Size"><option value="a">S</option><option value="b">M</option><option value="c">L</option></ak-seg><ak-seg value="a" disabled label="Locked"><option value="a">On</option><option value="b">Off</option></ak-seg>' },
  ],
  'ak-radio': [
    { title: 'One per line', html: '<ak-radio value="motion" label="Record"><option value="always">All the time</option><option value="motion">While something moves</option><option value="rule" disabled>When a rule says so</option><option value="never">Never</option></ak-radio>' },
  ],
  'ak-tabs': [
    { title: 'Sections', html: '<ak-tabs label="Settings" class="grow"><section name="stream" label="Stream"><div class="group"><div class="row"><span class="grow">Resolution</span><span class="val">1920 x 1080</span></div><div class="row"><span class="grow">Frames per second</span><span class="val">25</span></div></div></section><section name="rules" label="Rules"><ak-empty heading="No rules yet" text="A rule says what happens when an event occurs."><button class="pill small primary">Add a rule</button></ak-empty></section><section name="about" label="About"><p class="sec">Version 1.0.0</p></section></ak-tabs>' },
  ],
  'ak-field': [
    { title: 'Text', html: '<ak-field label="Name" placeholder="Front door" hint="Shown in the list of cameras."></ak-field><ak-field label="Timeout" value="250" unit="ms"></ak-field>' },
    { title: 'Password and search', html: '<ak-field type="password" label="Password" value="correct horse"></ak-field><ak-field type="search" label="Search" placeholder="Search recordings" value="door"></ak-field>' },
    { title: 'Wrong, disabled, read only', html: '<ak-field label="Address" value="192.168.0" error="This is not a complete address."></ak-field><ak-field label="Serial number" value="ACCC8E000000" readonly></ak-field><ak-field label="Disabled" value="Nothing to do" disabled></ak-field>' },
    { title: 'Several lines', html: '<ak-field label="Note" rows="3" placeholder="What this camera watches"></ak-field>' },
  ],
  'ak-number': [
    { title: 'Stepped or typed', note: 'Hold a button to go on. Arrow keys step, Page keys step ten times.', html: '<ak-number label="Frames per second" value="25" min="1" max="60" unit="fps"></ak-number><ak-number label="Gain" value="1.50" min="0" max="4" step="0.25"></ak-number><ak-number label="Empty" min="0" max="10"></ak-number><ak-number label="Disabled" value="3" disabled></ak-number>' },
  ],
  'ak-slider': [
    { title: 'With number', html: '<ak-slider label="Brightness" value="60" unit="%"></ak-slider><ak-slider label="Threshold" value="0.3" min="0" max="1" step="0.1"></ak-slider>' },
    { title: 'Without number, disabled', html: '<ak-slider label="Volume" value="30" no-value></ak-slider><ak-slider label="Disabled" value="80" disabled></ak-slider>' },
  ],
  'ak-crop': [
    { title: 'With a picture, and round', note: 'Drag the picture, turn the wheel over it or use the slider.', html: '<ak-crop demo label="Sample"></ak-crop><ak-crop demo shape="round" label="Round sample"></ak-crop>' },
    { title: 'Without a picture, disabled', html: '<ak-crop label="Empty"></ak-crop><ak-crop demo disabled label="Disabled"></ak-crop>' },
  ],
  'ak-color': [
    { title: 'A colour, with swatches, none', note: 'Drag in the square, or type the hex value.', html: '<ak-color label="Text colour" value="#ffcc00"></ak-color><ak-color label="Marker" value="#e5484d" swatches="#ffffff #000000 #ffcc00 #e5484d #30a46c #0091ff"></ak-color><ak-color label="Background"></ak-color>' },
    { title: 'With opacity', note: 'The value then has four pairs.', html: '<ak-color label="Zone fill" value="#0091ff80" alpha></ak-color>' },
    { title: 'In a row, compact, disabled', html: '<div class="group grow" density="compact"><div class="row"><span class="grow">Text colour</span><ak-color label="Text colour" value="#ffffff"></ak-color></div><div class="row"><span class="grow">Locked</span><ak-color label="Locked" value="#30a46c" disabled></ak-color></div></div>' },
  ],
  'ak-date': [
    { title: 'A day, nothing chosen', html: '<ak-date label="From" value="2026-12-05"></ak-date><ak-date label="Until" placeholder="Open end"></ak-date>' },
    { title: 'A time, day and time', html: '<ak-date label="Start" type="time" value="06:30"></ak-date><ak-date label="Valid until" type="datetime" value="2026-12-24T18:00"></ak-date>' },
    { title: 'With a first and a last day, week from Sunday', html: '<ak-date label="Recording day" value="2026-12-10" min="2026-12-03" max="2026-12-20" first-day="0" required></ak-date>' },
    { title: 'In a row, compact, disabled', html: '<div class="group grow" density="compact"><div class="row"><span class="grow">Restart at</span><ak-date label="Restart at" type="time" value="03:00"></ak-date></div><div class="row"><span class="grow">Licence until</span><ak-date label="Licence until" value="2027-06-30" disabled></ak-date></div></div>' },
  ],
  'ak-meter': [
    { title: 'Without limits, ok, warning, bad', html: '<ak-meter label="Upload" value="40" unit="%"></ak-meter><ak-meter label="Processor" value="35" low="70" high="90" unit="%"></ak-meter><ak-meter label="Memory" value="78" low="70" high="90" unit="%"></ak-meter><ak-meter label="Temperature" value="84" min="20" max="90" low="65" high="80" unit="\u00b0C"></ak-meter>' },
    { title: 'Much is good', note: 'With good="high" the colours turn round.', html: '<ak-meter label="Signal" value="82" low="30" high="60" good="high" unit="%"></ak-meter><ak-meter label="Signal" value="18" low="30" high="60" good="high" unit="%"></ak-meter>' },
    { title: 'In a row, without figure', html: '<div class="group grow"><div class="row"><span class="grow">SD card<span class="sub">107 GB of 125 GB free</span></span><ak-meter label="SD card used" value="14" low="80" high="95" no-value></ak-meter></div></div>' },
  ],
  'ak-tiles': [
    { title: 'Figures', html: '<ak-tiles class="grow" label="Stream"><li data-value="25" data-unit="fps">Frame rate</li><li data-value="4.2" data-unit="Mbit/s" data-sub="H.264, 1920 x 1080">Bitrate</li><li data-value="3" data-sub="2 viewers, 1 recorder">Clients</li><li data-value="12" data-unit="ms">Delay</li></ak-tiles>' },
    { title: 'With a warning and a bad one, compact, narrow tiles', html: '<ak-tiles class="grow" density="compact" min-width="110"><li data-value="91" data-unit="%" data-kind="bad">Processor</li><li data-value="74" data-unit="%" data-kind="warn">Memory</li><li data-value="48" data-unit="\u00b0C" data-kind="ok">Temperature</li><li data-value="107" data-unit="GB">Free</li><li data-value="0">Dropped</li></ak-tiles>' },
  ],
  'ak-table': [
    { title: 'Written as a table, sorted by name', note: 'Press a column head to sort; again turns the order. The size is sorted by its bytes, not by its text.', html: '<ak-table class="grow" sort="name" label="Clips"><table><thead><tr><th data-key="name" data-sort>Name</th><th data-key="when" data-sort>Recorded</th><th data-key="size" data-sort data-align="end">Size</th></tr></thead><tbody><tr><td>Yard.mp4</td><td data-value="3">5 Dec, 09:12</td><td data-value="1270000">1.3 MB</td></tr><tr><td>entrance 2.mp4</td><td data-value="1">3 Dec, 22:40</td><td data-value="48200000">48.2 MB</td></tr><tr><td>entrance 10.mp4</td><td data-value="2">4 Dec, 07:05</td><td data-value="9800000">9.8 MB</td></tr></tbody></table></ak-table>' },
    { title: 'Rows that can be pressed, compact', html: '<ak-table class="grow" selectable density="compact" label="Devices"><table><thead><tr><th data-key="name">Device</th><th data-key="ip" data-mono>Address</th><th data-key="state">State</th></tr></thead><tbody><tr><td>Front door</td><td>front-door.local</td><td>Recording</td></tr><tr><td>Car park</td><td>car-park.local</td><td>Idle</td></tr></tbody></table></ak-table>' },
    { title: 'No rows', html: '<ak-table class="grow" empty="No recordings yet"><table><thead><tr><th data-key="name">Name</th><th data-key="size" data-align="end">Size</th></tr></thead><tbody></tbody></table></ak-table>' },
  ],
  'ak-chart': [
    { title: 'Bars of one series over a day', note: 'time: the places are times. Move over the bars, or focus the chart and use the arrow keys.', html: '<ak-chart class="grow" id="c-one" time unit="objects" no-legend label="Objects per hour"></ak-chart>' },
    { title: 'Stacked, with average, peak and zoom', note: 'stacked average peak zoom: the legend carries each series\' sum over the part that is seen and switches a series off; the slider shows a part (drag the window or its ends, two presses show all).', html: '<div class="grow stack"><ak-chart id="c-stack" time stacked average peak zoom></ak-chart><output id="c-stack-out" class="said"></output></div>' },
    { title: 'Side by side', note: 'Without stacked the bars of a place stand beside each other. Names instead of times.', html: '<ak-chart class="grow" id="c-side"></ak-chart>' },
    { title: 'Lines', note: 'type="line" total="mean" unit="km/h" decimals="1": the legend carries means; a place without a figure is a gap.', html: '<ak-chart class="grow" id="c-line" type="line" time total="mean" unit="km/h" decimals="1"></ak-chart>' },
    { title: 'Stacked lines', html: '<ak-chart class="grow" id="c-area" type="line" time stacked></ak-chart>' },
    { title: 'Compared with another span', note: 'compare: one more series with times of its own, dashed, over the whole width; its times stand under the chart\'s and in the tooltip. Here today over yesterday.', html: '<ak-chart class="grow" id="c-compare" time unit="objects"></ak-chart>' },
    { title: 'Two thousand bars', note: 'A week in steps of five minutes, with a figure written by the app (format).', html: '<ak-chart class="grow" id="c-many" time zoom average></ak-chart>' },
    { title: 'Being read, and nothing to show', html: '<ak-chart class="grow short" id="c-loading" time loading></ak-chart><ak-chart class="grow short" id="c-empty" empty-text="No objects in this time"></ak-chart>' },
    { title: 'Saved as a picture', note: 'png({ title }) gives the chart as it is seen, with a title and the legend.', html: '<button class="pill small" data-chart-png="c-stack">Make the picture</button><img id="c-png" class="shot" alt="The chart as a picture" hidden>' },
  ],
  'ak-split': [
    { title: 'Side by side, with limits', note: 'Drag the bar, or focus it and use the arrow keys. A double click puts it back.', html: '<ak-split class="grow tall" value="35" min="20" max="70" label="Resize the list"><div class="pane-demo">List</div><div class="pane-demo">Picture</div></ak-split>' },
    { title: 'One above the other', html: '<ak-split class="grow tall" orientation="vertical" value="60"><div class="pane-demo">Picture</div><div class="pane-demo">Details</div></ak-split>' },
    { title: 'Disabled', html: '<ak-split class="grow tall" value="50" disabled><div class="pane-demo">Left</div><div class="pane-demo">Right</div></ak-split>' },
  ],
  'ak-select': [
    { title: 'Chosen, and nothing chosen', note: 'Typing letters goes to the option that starts with them.', html: `<ak-select label="Resolution" value="1080">${RES}</ak-select><ak-select label="Stream profile" placeholder="Pick a profile"><option>Quality</option><option>Balanced</option><option>Bandwidth</option><option>Mobile</option></ak-select>` },
    { title: 'In a row, compact, disabled, empty', html: `<div class="group grow" density="compact"><div class="row"><span class="grow">Resolution</span><ak-select label="Resolution" value="720">${RES}</ak-select></div><div class="row"><span class="grow">Locked</span><ak-select label="Locked" value="1080" disabled>${RES}</ak-select></div><div class="row"><span class="grow">Nothing to choose</span><ak-select label="Nothing to choose"></ak-select></div></div>` },
  ],
  'ak-menu': [
    { title: 'A button with a list', html: '<ak-menu label="More for this recording"><option value="download" icon="copy">Download</option><option value="rename">Rename</option><option value="lock" disabled>Lock</option><option value="delete" icon="trash" danger>Delete</option></ak-menu><ak-menu text="Add" icon="plus" label="Add"><option value="rule">A rule</option><option value="area">An area</option></ak-menu><ak-menu class="small" align="end" label="Small, lined up at the end"><option value="a">First</option><option value="b">Second</option></ak-menu>' },
  ],
  'ak-dialog': [
    { title: 'Opened by a button', note: 'The focus goes inside and comes back. Escape or a press beside it closes it.', html: '<button class="pill" data-open="rename">Rename</button><ak-dialog id="rename" label="Rename the camera"><ak-field label="Name" value="Front door"></ak-field><button slot="foot" class="pill" data-close>Cancel</button><button slot="foot" class="pill primary" data-close="save">Save</button></ak-dialog>' },
    { title: 'A question, and a button pressed twice', note: 'confirmDialog() asks with a dialog; data-confirm asks on the button itself.', html: '<button class="pill" data-ask>Restart the app</button><button class="pill" data-confirm="Really delete?" data-said="Deleted">Delete the recording</button>' },
    { title: 'Toasts', note: 'toast(text, { kind, action }). They leave by themselves; a failure stays longer.', html: '<button class="pill" data-toast="">Saved</button><button class="pill" data-toast="ok">With a dot</button><button class="pill" data-toast="bad">A failure</button><button class="pill" data-toast="undo">With undo</button>' },
    { title: 'Tooltips', note: 'data-tip on anything. Shown under the pointer after a moment, and with the keyboard focus at once.', html: `<button class="pill icon" aria-label="Refresh" data-tip="Read the list again">${icon('refresh')}</button><button class="pill icon" aria-label="Settings" data-tip="Settings of this view">${icon('cog')}</button>` },
    { title: 'A wide one', note: 'For a chart or a table: as wide as the page, up to 1400 pixels.', html: '<button class="pill" data-open="widedlg" aria-pressed="true">Figures</button><ak-dialog id="widedlg" wide label="Figures of the week"><p>A chart or a table goes here.</p><button slot="foot" class="pill" data-close>Close</button></ak-dialog>' },
  ],
  'ak-icon': [
    { title: 'Every name', html: iconNames.map((n) => `<span class="ico" data-tip="${n}" tabindex="0"><ak-icon name="${n}"></ak-icon></span>`).join('') },
  ],
  'ak-spinner': [{ title: 'Alone, and with text', html: '<ak-spinner></ak-spinner><ak-spinner label="Reading the settings"></ak-spinner>' }],
  'ak-progress': [{ title: 'Known and unknown', html: '<div class="grow stack"><ak-progress value="40" label="Upload"></ak-progress><ak-progress value="100" label="Done"></ak-progress><ak-progress label="Preparing"></ak-progress></div>' }],
  'ak-empty': [
    { title: 'Nothing there', html: '<ak-empty class="grow" heading="No recordings yet" text="They appear here once a rule has recorded something."></ak-empty>' },
    { title: 'Failed, with a way to try again', html: '<ak-empty class="grow" kind="error" heading="The camera did not answer" text="It may be restarting."><button class="pill small">Try again</button></ak-empty>' },
    { title: 'Being read', html: '<ak-empty class="grow" kind="loading" heading="Reading the recordings"></ak-empty>' },
  ],
  'ak-banner': [
    { title: 'Four kinds', html: '<div class="grow stack"><ak-banner>A new version of the app is available.</ak-banner><ak-banner kind="ok">The licence is valid until the end of next year.</ak-banner><ak-banner kind="warn" closable>The SD card is almost full. <button class="pill tiny">Open storage</button></ak-banner><ak-banner kind="bad">The camera is not reachable. Trying again.</ak-banner></div>' },
  ],
  'ak-theme': [{ title: 'Dark and light', note: 'Remembers the choice in this browser.', html: '<ak-theme store="acapkit.theme"></ak-theme>' }],
  'ak-ptz': [
    { title: 'Everything the camera offers', note: 'Hold an arrow: one move goes out, and one stop when you let go. With the focus inside, the arrow keys, + and -, and Home work too.', html: '<ak-ptz src="fake/ptz"></ak-ptz>' },
    { title: 'Over a picture', note: 'With the attribute over it lies at the bottom left on a dark plate, quiet until it is used. In an app: in the overlay slot of ak-live.', html: '<div class="grow tall picture"><ak-ptz over src="fake/ptz"></ak-ptz></div>' },
    { title: 'Zoom only, without presets, compact, disabled', html: '<ak-ptz src="fake/ptz-zoom"></ak-ptz><ak-ptz src="fake/ptz-plain"></ak-ptz><ak-ptz src="fake/ptz" density="compact"></ak-ptz><ak-ptz src="fake/ptz" disabled></ak-ptz>' },
    { title: 'No PTZ, and a camera that does not answer', note: 'Both show nothing: something a camera cannot do is a state, not an error. The page reads the state when it wants to say so.', html: '<ak-ptz src="fake/ptz-none"></ak-ptz><ak-ptz src="fake/ptz-error"></ak-ptz><span class="sec" id="ptz-none">Nothing is drawn here.</span>' },
    { title: 'A camera that refuses', note: 'Somebody else controls it: each command fails with the sentence of the camera.', html: '<ak-ptz src="fake/ptz-refuse"></ak-ptz>' },
  ],
  'ak-status': [
    { title: 'Everything present', html: '<ak-status class="grow" src="fake/info" device="fake/device"></ak-status>' },
    { title: 'Something missing', note: 'Each with the reason the app gave.', html: '<ak-status class="grow" src="fake/info-missing" device="fake/device"></ak-status>' },
    { title: 'The app does not answer', html: '<ak-status class="grow" src="fake/info-error" device=""></ak-status>' },
    { title: 'Reading takes long', html: '<ak-status class="grow" src="fake/info-slow" device=""></ak-status>' },
  ],
  'ak-event-log': [
    { title: 'Watching an event', note: 'The fake event happens every second and a half.', html: '<ak-event-log class="grow" src="fake/events" topic="tns1:Device/tnsaxis:IO/VirtualInput" max="6"></ak-event-log>' },
    { title: 'No event chosen, and one that cannot be watched', html: '<ak-event-log class="grow" src="fake/events"></ak-event-log><ak-event-log class="grow" src="fake/events-error" topic="tns1:Device/tnsaxis:IO/VirtualInput"></ak-event-log>' },
  ],
  'ak-live': [
    { title: 'Playing', note: 'A test picture stands in for the camera. Space stops, F is full screen, S shows figures, a double click zooms.', html: '<ak-live class="grow" demo="playing" resolution="1280x720" resolutions="1920x1080,1280x720,640x360" codecs="h264,h265"></ak-live>' },
    { title: 'With an overlay and an own button', note: 'What lies in the overlay slot keeps its place on the picture, also when zoomed.', html: '<ak-live class="grow" id="overlaid" demo="playing" resolution="640x360" hide="source snapshot"><div slot="overlay" class="mark"></div><button slot="controls" class="pill tiny" id="own">Own button</button></ak-live>' },
    { title: 'Connecting', html: '<ak-live class="half" demo="connecting"></ak-live>' },
    { title: 'The stream is lost', note: 'It tries again after 1, 2, 5, 10, then every 30 seconds.', html: '<ak-live class="half" demo="closed"></ak-live>' },
    { title: 'Not allowed', html: '<ak-live class="half" demo="denied"></ak-live>' },
    { title: 'Cannot be shown', html: '<ak-live class="half" demo="unsupported" codec="h265"></ak-live>' },
    { title: 'Not started, without controls', note: 'Other code calls play().', html: '<ak-live class="half" id="bare" demo="playing" paused no-controls></ak-live><button class="pill small" data-live="bare">play()</button>' },
    { title: 'Sizes and codecs from the camera', note: 'resolutions="camera" codecs="camera": the camera is asked what the channel has. H.265 has fewer sizes here.', html: '<ak-live class="half" id="fromcam" demo="playing" resolutions="camera" codecs="camera" resolution="1280x720"></ak-live>' },
    { title: 'With figures of the app', note: 'The app sets figures of its own: the box of figures (the chart button, or S) shows them above those of the stream.', html: '<ak-live class="half" id="figured" demo="playing" resolution="640x360" hide="source snapshot"></ak-live>' },
    { title: 'A look for the picture alone', note: 'The part "picture" is the video without what lies over it: here ak-live::part(picture) is blurred, grey and darker, and the mark in the overlay stays sharp and in its colour.', html: '<ak-live class="half" id="veiled" demo="playing" resolution="640x360" hide="source snapshot"><div slot="overlay" class="mark"></div></ak-live>' },
    { title: 'A layer that is not zoomed', note: 'The slot "surface" covers the frame and keeps its size. The cross is drawn by the page on a canvas, one screen pixel wide, at the middle of the mark; the mark lies in the slot "overlay" and is zoomed with the picture. Zoom in (double click, the wheel with Ctrl, + and -): the mark grows, the cross stays as fine and stays on its place.', html: '<ak-live class="half" id="surfaced" demo="playing" resolution="640x360" hide="source snapshot"><div slot="overlay" class="mark"></div><canvas slot="surface" class="layer"></canvas></ak-live>' },
    { title: 'With a filter of the app', note: 'filter="filters/invert.js": a module of the page draws every picture in the worker that decodes, here with light and dark changed over. The button sets filterSettings (a tint), which the filter gets with the next picture.', html: '<ak-live class="half" id="filtered" demo="playing" resolution="640x360" hide="source" filter="filters/invert.js"></ak-live><button class="pill small" data-filter="filtered">Tint</button>' },
    { title: 'Outlines only, drawn by the graphics processor', note: 'The kit brings this one: filter="kit/components/live/filters/edges.js" in an app (here the path from the gallery). It makes a canvas of its own with WebGL and draws its result onto the picture; filterSettings { level } is how light the outlines are. Where a browser has no WebGL for a worker the picture is shown as it comes, and filterError says why.', html: '<ak-live class="half" id="edged" demo="playing" resolution="640x360" hide="source" filter="../ui/components/live/filters/edges.js"></ak-live>' },
    { title: 'A filter that cannot be loaded', note: 'The picture is shown as it comes, and the event filterchange says why.', html: '<ak-live class="half" id="unfiltered" demo="playing" resolution="640x360" hide="source snapshot" filter="filters/missing.js"></ak-live>' },
  ],
  'ak-draw': [
    { title: 'Drawing on the live picture', note: 'Choose a tool and press or drag on the picture. A polygon grows by a corner per press; Enter, a double press or a press on its first corner ends it.', html: '<div class="grow stack"><div class="wrap"><ak-seg id="drawtool" value="rect" label="Tool"><option value="">Change only</option><option value="point">Point</option><option value="line">Line</option><option value="rect">Rectangle</option><option value="polygon">Polygon</option></ak-seg><button class="pill small" data-draw="undo">Undo</button><button class="pill small" data-draw="redo">Redo</button><button class="pill small" data-draw="clear" data-confirm="Remove all?">Clear</button></div><ak-live demo="playing" resolution="1280x720" hide="source snapshot stats" bar="below"><ak-draw slot="overlay" id="draw" tool="rect" direction></ak-draw></ak-live></div>' },
    { title: 'Shown only', note: 'readonly: shapes with labels and their own colours; presses go through. A rectangle is solid corners with dotted edges; only the polygon here is filled (fill: true), the attribute filled fills all. What is said about a shape stands at its sides as badges: label above, notes right, below and left.', html: '<div class="canvas"><ak-draw id="shown" readonly></ak-draw></div>' },
    { title: 'Squares, at most two', note: 'aspect="1" keeps the shape in pixels of the picture; max="2" stops after two.', html: '<div class="canvas"><ak-draw id="squares" tool="rect" aspect="1" max="2"></ak-draw></div>' },
    { title: 'A line with bends', note: 'line-points="5": a line is drawn by dragging; the selected line shows a dot on the middle of each part, and dragging it makes a new point there, up to five. Two presses on a point, or Delete, take it out. The arrow stands at the middle of the line and holds for all of it.', html: '<div class="canvas"><ak-draw id="bends" tool="line" direction line-points="5"></ak-draw></div>' },
  ],
  'ak-license': [
    { title: 'No license yet', note: 'Paste a key and press Enter key. Here any text of three parts that starts with AK1. is taken (AK1.x.y); with "demo" in it, it is a demo; with "other" in it, it is refused as a key for another device. A real app checks the signature, the app, the serial number and the day.', html: '<ak-license class="grow" src="fake/license"></ak-license>' },
    { title: 'Licensed', html: '<ak-license class="grow" src="fake/license-licensed"></ak-license>' },
    { title: 'A demo', note: 'The vendor\'s page is still offered, to buy a license before the demo ends.', html: '<ak-license class="grow" src="fake/license-demo"></ak-license>' },
    { title: 'The last day of a demo', html: '<ak-license class="grow" src="fake/license-lastday"></ak-license>' },
    { title: 'The demo ended', html: '<ak-license class="grow" src="fake/license-expired"></ak-license>' },
    { title: 'A key for another device', html: '<ak-license class="grow" src="fake/license-other"></ak-license>' },
    { title: 'A key that is not valid', html: '<ak-license class="grow" src="fake/license-invalid"></ak-license>' },
    { title: 'The serial number is not known', note: 'On a PC, or when the device did not answer: nothing can be checked, so the part that is sold stays off.', html: '<ak-license class="grow" src="fake/license-noserial"></ak-license>' },
    { title: 'Licensing off', note: 'A development build ("license": "off" in acap.json): the app runs without a key, and says so. Such a package is named *_license_off.eap, and the build makes no release of it.', html: '<ak-license class="grow" src="fake/license-off"></ak-license>' },
    { title: 'A key that cannot be kept', html: '<ak-license class="grow" src="fake/license-refuse"></ak-license>' },
    { title: 'A user of a lower level', note: 'src is the administrator\'s address. This user is refused there, so the state is read from the viewer\'s address and no key can be entered.', html: '<ak-license class="grow" src="fake/admin/license-low"></ak-license>' },
    { title: 'Not allowed', html: '<ak-license class="grow" src="fake/admin/license-denied"></ak-license>' },
    { title: 'Reading failed', html: '<ak-license class="grow" src="fake/license-error"></ak-license>' },
    { title: 'Reading takes long', html: '<ak-license class="grow" src="fake/license-slow"></ak-license>' },
  ],
  'ak-params': [
    { title: 'Settings of every kind', note: 'Change something: it is saved at once. Gain goes onto quarters, as the app keeps it.', html: '<ak-params class="grow" id="params" src="fake/settings"></ak-params>' },
    { title: 'Camera parameters', note: 'The same form over the parameters of the camera (acapkit-param): the app\'s own, a secret that is never sent back, and parameters of the device that are only shown. A value that is only read is plain text on the strip.', html: '<ak-params class="grow" src="fake/settings-camera"></ak-params>' },
    { title: 'A change that cannot be kept', note: 'The sentence comes from the app and stands where the hint was, and the field gets a red ring.', html: '<ak-params class="grow" src="fake/settings-refuse"></ak-params>' },
    { title: 'Read only', html: '<ak-params class="grow" src="fake/settings-denied" readonly></ak-params>' },
    { title: 'Reading failed', html: '<ak-params class="grow" src="fake/settings-error"></ak-params>' },
    { title: 'Reading takes long', html: '<ak-params class="grow" src="fake/settings-slow"></ak-params>' },
    { title: 'No settings', html: '<ak-params class="grow" src="fake/settings-none"></ak-params>' },
    { title: 'A user of a lower level', note: 'src is the administrator\'s address. This user is refused there, so the form is read from the viewer\'s address and nothing can be changed.', html: '<ak-params class="grow" src="fake/admin/settings-low"></ak-params>' },
  ],
  'ak-log': [
    { title: 'Lines of two days', note: 'A warning, an error of two lines. Each reading adds a line here.', html: '<ak-log class="grow" src="fake/log" every="6"></ak-log>' },
    { title: 'Nothing written yet', html: '<ak-log class="grow" src="fake/log-empty" every="0"></ak-log>' },
    { title: 'Not an administrator', html: '<ak-log class="grow" src="fake/log-denied" every="0"></ak-log>' },
    { title: 'The camera does not answer', html: '<ak-log class="grow" src="fake/log-error" every="0"></ak-log>' },
    { title: 'Filling a pane', note: 'fill: the lines take the height it is given. For a log that has a pane to itself.', html: '<div class="grow tall"><ak-log fill src="fake/log" every="0"></ak-log></div>' },
  ],
  'ak-files': [
    { title: 'Files', note: 'Add files or drop them on the list: they are sent in pieces. Rename, remove (press twice), download.', html: '<ak-files class="grow" src="fake/files"></ak-files>' },
    { title: 'Nothing there yet', html: '<ak-files class="grow" src="fake/files-empty"></ak-files>' },
    { title: 'Pictures only, 1 MB at most', note: 'What does not fit is refused before anything is sent.', html: '<ak-files class="grow" src="fake/files-pictures"></ak-files>' },
    { title: 'The folder is full', note: 'The app refuses; its sentence stands under the file.', html: '<ak-files class="grow" src="fake/files-full"></ak-files>' },
    { title: 'Read only', html: '<ak-files class="grow" src="fake/files" readonly></ak-files>' },
    { title: 'Listing failed', html: '<ak-files class="grow" src="fake/files-error"></ak-files>' },
    { title: 'Listing takes long', html: '<ak-files class="grow" src="fake/files-slow"></ak-files>' },
    { title: 'On the SD card', note: 'The app says how much room is left; a file that does not fit is refused before anything is sent.', html: '<ak-files class="grow" src="fake/files-card"></ak-files>' },
    { title: 'No SD card', note: 'The sentence is the app\'s. The list is looked for again every few seconds, so it appears when a card is put in.', html: '<ak-files class="grow" src="fake/files-nocard"></ak-files>' },
    { title: 'A user of a lower level', note: 'src is the administrator\'s address. This user is refused there, so the list is read from the viewer\'s address: download only.', html: '<ak-files class="grow" src="fake/admin/files-low"></ak-files>' },
  ],
  'ak-event-picker': [
    { title: 'Nothing chosen', note: 'Open it: search, arrow keys, Enter, Escape.', html: '<ak-event-picker src="fake/events"></ak-event-picker>' },
    { title: 'Chosen', note: 'The name is read from the camera; until then the end of the topic is shown.', html: '<ak-event-picker src="fake/events" value="tns1:VideoSource/tnsaxis:DayNightVision"></ak-event-picker>' },
    { title: 'With key values', note: 'After the event, the user chooses values of its keys.', html: '<ak-event-picker src="fake/events" keys label="Trigger"></ak-event-picker>' },
    { title: 'Chosen with values, with insight', note: 'The info button shows everything the camera says about the event. In the list: the info button of a row, or Shift+Enter.', html: '<ak-event-picker id="insight" src="fake/events" keys></ak-event-picker>' },
    { title: 'Only events with a state', note: 'For a rule that holds something while the event is on.', html: '<ak-event-picker src="fake/events" only="state"></ak-event-picker>' },
    { title: 'Reading takes long', note: 'Three seconds here.', html: '<ak-event-picker src="fake/events-slow"></ak-event-picker>' },
    { title: 'No events', html: '<ak-event-picker src="fake/events-empty"></ak-event-picker>' },
    { title: 'The camera does not answer', note: 'With a way to try again.', html: '<ak-event-picker src="fake/events-error"></ak-event-picker>' },
    { title: 'Fails once, then works', note: 'Press “Try again” in the dialog.', html: '<ak-event-picker src="fake/events-flaky"></ak-event-picker>' },
    { title: 'Not allowed', note: 'A viewer opens a picker that needs an operator.', html: '<ak-event-picker src="fake/events-denied"></ak-event-picker>' },
    { title: 'Disabled', html: '<ak-event-picker src="fake/events" disabled></ak-event-picker>' },
    { title: 'Compact', note: 'density="compact" on the picker, or on anything around it.', html: '<ak-event-picker src="fake/events" keys density="compact"></ak-event-picker>' },
  ],
};

const TOKENS = ['--bg', '--panel', '--group', '--surface', '--surface-hover', '--field', '--sep', '--text', '--sec', '--accent', '--fill', '--danger', '--orange', '--red', '--green', '--blue'];

function designPage() {
  return `
    <h1>The design</h1>
    <p class="lead-text">One idea, used at every size: <strong>a control never floats on a surface. It lies in a piece that is cut out of it.</strong> The cut has the colour of what is behind the surface, and its corner is rounded the other way, so the surface seems to flow around the control. That is the inverted border. This page is built from the same stylesheet.</p>
    <h2>The idea in three sizes</h2>
    <div class="idea">
      <div class="group">
        <div class="row"><span class="cut start"><span class="go">${icon('info')}</span></span><span class="grow"><span class="title">1. The page and its surfaces</span><span class="sub">The page has the background colour. On it lie rounded surfaces: the panes of the app. Nothing else touches the page colour.</span></span></div>
        <div class="row"><span class="cut start"><span class="go">${icon('info')}</span></span><span class="grow"><span class="title">2. Notches</span><span class="sub">What belongs to a whole pane (its name, its tabs, its main button) lies in a notch: the page colour cut into the pane's corner or edge.</span></span></div>
        <div class="row"><span class="cut start"><span class="go">${icon('info')}</span></span><span class="grow"><span class="title">3. Strips and pockets</span><span class="sub">Inside a pane the same cut is made again, smaller: a row is a strip, and what can be changed lies in a pocket cut into the strip's end.</span></span></div>
      </div>
    </div>
    <h2>Notches: the cut in a pane</h2>
    <p class="lead-text">A notch takes a corner or the middle of an edge of a pane: <code>tl</code>, <code>tr</code>, <code>bl</code>, <code>br</code>, <code>tc</code>, <code>bc</code>. It holds pills. Use one for what concerns the whole pane; never put a notch inside a strip.</p>
    <div class="demo"><div class="stage onpage"><div class="pane frame">
      <div class="surface"></div>
      <div class="notch tl"><span class="pill small">tl</span></div><div class="notch tr"><span class="pill small">tr</span></div>
      <div class="notch bl"><span class="pill small">bl</span></div><div class="notch br"><span class="pill small">br</span></div>
      <div class="notch tc"><span class="pill small">tc</span></div><div class="notch bc"><span class="pill small">bc</span></div>
    </div></div><pre>${esc('<div class="pane">\n  <div class="surface"> ... </div>\n  <div class="notch tl"><span class="pill lead">My App</span></div>\n  <div class="notch tr"><button class="pill primary">Save</button></div>\n</div>')}</pre></div>
    <h2>Strips, pockets and discs: the cut in a row</h2>
    <p class="lead-text">Three steps, always in this order: the <strong>strip</strong> carries the label, a <strong>pocket</strong> in the pane's colour is cut into its end, and in the pocket lies the <strong>control</strong> or a <strong>disc</strong> with an icon. The shape says what can be done, not the colour:</p>
    <div class="group">
      <div class="row"><span class="grow">A value that is only read</span><span class="val">plain text on the strip</span></div>
      <div class="row"><span class="grow">A value that can be changed</span><ak-field label="Example" value="in a pocket"></ak-field></div>
      <div class="row"><span class="grow">A choice</span><ak-seg label="Choice" value="a"><option value="a">in a</option><option value="b">pocket</option></ak-seg></div>
      <button class="row" type="button"><span class="cut start"><span class="go">${icon('folder')}</span></span><span class="grow"><span class="title">A strip that is pressed as a whole</span><span class="sub">A disc at its start says what it is, one at its end where it leads</span></span><span class="cut end"><span class="go">${icon('next')}</span></span></button>
    </div>
    <div class="caprow"><span class="cap">A form</span><button class="round" type="button" aria-label="Add" data-tip="A round button beside a caption adds to the list under it">${icon('plus')}</button></div>
    <div class="group">
      <div class="row"><span class="grow">Name</span><ak-field label="Name" value="Entrance"></ak-field></div>
      <div class="row"><span class="grow">Address</span><span class="val">This camera</span></div>
      <div class="row"><span class="grow">Resolution</span><ak-select label="Resolution" value="1080"><option value="2160">3840 x 2160</option><option value="1080">1920 x 1080</option><option value="720">1280 x 720</option></ak-select></div>
      <div class="row"><span class="grow">Keep recordings</span><ak-seg label="Keep recordings" value="days"><option value="days">For days</option><option value="full">Until full</option></ak-seg></div>
      <div class="row"><span class="grow">Days</span><ak-number label="Days" value="7" min="1" max="365"></ak-number></div>
      <div class="row"><span class="grow">Marker</span><ak-color label="Marker" value="#ffcc00"></ak-color></div>
      <div class="row"><span class="grow"><span class="title">Record sound</span><span class="sub">A label with a line under it carries the contrast</span></span><ak-switch label="Record sound" checked></ak-switch></div>
      <div class="row" id="tallrow"><span class="grow"><span class="title">Keep for</span><span class="sub">A strip grows with a longer hint, the pocket does not: it keeps the height and the corner of one line at the strip's top edge, and the hint runs on below it.</span></span><ak-number label="Keep for" value="30" min="1" max="3650" unit="days"></ak-number></div>
      <div class="row"><span class="grow">Restart the stream</span><button class="pill small" type="button">Restart</button></div>
    </div>
    <p class="hint">A hint under a group says what the rows cannot.</p>
    <div class="cap">A list</div>
    <ak-table selectable icon="play" label="Cameras"><table><thead><tr><th data-key="name" data-sort>Name</th><th data-key="model">Model</th><th data-key="os">AXIS OS</th><th data-key="state">Storage</th></tr></thead><tbody><tr><td>Entrance</td><td>P3265-V</td><td>12.11</td><td>118.9 GB</td></tr><tr><td>Car park</td><td>P3265-LVE</td><td>12.11</td><td>No SD card</td></tr></tbody></table></ak-table>
    <div class="demo rules"><header>How to write it</header><pre>${esc('<div class="cap">Stream</div>\n<div class="group">\n  <!-- a control as the last child of a row gets its pocket by itself -->\n  <div class="row"><span class="grow">Resolution</span><ak-select label="Resolution"> ... </ak-select></div>\n  <!-- a value that is only read -->\n  <div class="row"><span class="grow">Address</span><span class="val">This camera</span></div>\n  <!-- several controls, or your own: say the pocket -->\n  <div class="row"><span class="grow">Clip</span><span class="pocket"><button class="pill small">Rename</button><button class="pill small icon"> ... </button></span></div>\n  <!-- a strip that is pressed as a whole, with a disc at each end -->\n  <button class="row"><span class="cut start"><span class="go"> icon </span></span><span class="grow"><span class="title">Entrance</span><span class="sub">P3265-V</span></span><span class="cut end"><span class="go"> arrow </span></span></button>\n</div>')}</pre></div>
    <h2>The rules</h2>
    <div class="group">
      <div class="row"><span class="grow"><span class="title">One strip, one thing</span><span class="sub">A strip is one setting, one file, one device. Strips of a kind stand in a group, 4 pixels apart, with a caption above.</span></span></div>
      <div class="row"><span class="grow"><span class="title">A pocket only at an end</span><span class="sub">The control is at the right end, a disc that says what the strip is at the left end. Nothing is cut into the middle.</span></span></div>
      <div class="row"><span class="grow"><span class="title">Everything round</span><span class="sub">Buttons are pills, fields are pills, icons lie in discs. A pocket's inner corner has half the strip's height, so the control lies in it with an even gap of 5 pixels.</span></span></div>
      <div class="row"><span class="grow"><span class="title">Labels are quiet, values are strong</span><span class="sub">A label is grey, what is read or changed is white. One fill colour marks the one thing that is on or primary.</span></span></div>
      <div class="row"><span class="grow"><span class="title">No lines, no shadows on a pane</span><span class="sub">Things are told apart by the step in colour between page, pane, strip and field. Only what floats above the page (a list that opened, a dialog) has a shadow.</span></span></div>
    </div>
    <h2>Colours</h2>
    <div class="swatches">${TOKENS.map((t) => `<div class="swatch"><i data-token="${t}"></i><span>${t}</span></div>`).join('')}</div>
    <h2>Pills</h2>
    <div class="wrap">
      <button class="pill">Default</button><button class="pill primary">Primary</button><button class="pill danger">Danger</button>
      <button class="pill" aria-pressed="true">Pressed</button><button class="pill" disabled>Disabled</button>
      <button class="pill icon" aria-label="Search">${icon('search')}</button>
      <button class="pill small">Small</button><button class="pill small icon" aria-label="Refresh">${icon('refresh')}</button>
      <button class="pill tiny">Tiny</button><button class="pill tiny icon" aria-label="Close">${icon('close')}</button>
    </div>
    <h2>Status badges</h2>
    <p class="lead-text">A state is a tone, not a mark: <code>class="badge"</code> with <code>on</code>, <code>warn</code> or <code>bad</code> is a neutral pill with an arc in that tone around its start; the words keep the colour of the text. As the last thing in a strip it is cut into the strip's end like the pocket of a control. Without a tone it only says something.</p>
    <div class="wrap" id="badges"><span class="badge">12 devices</span><span class="badge on">Running</span><span class="badge warn">Waiting</span><span class="badge bad">Failed</span><span class="badge on arc-end">arc-end</span><span class="badge warn arc-top">arc-top</span><span class="badge arc-bottom">arc-bottom</span></div>
    <div class="group" id="badgerows">
      <div class="row"><span class="grow"><span class="title">Recorder</span><span class="sub">Writes to the SD card</span></span><span class="badge on">Running</span></div>
      <div class="row"><span class="grow"><span class="title">Network share</span><span class="sub">Not reachable for two minutes</span></span><span class="badge warn">Waiting</span></div>
      <div class="row"><span class="grow"><span class="title">Upload</span><span class="sub">The server refused the login</span></span><span class="badge bad">Failed</span></div>
      <div class="row"><span class="grow"><span class="title">Schedule</span><span class="sub">Nothing planned</span></span><span class="badge">Off</span></div>
    </div>
    <h2>Density</h2>
    <p class="lead-text">Three densities, as an attribute on any element: <code>density="default"</code>, <code>"comfortable"</code>, <code>"compact"</code>. Everything inside follows, also inside components. Use compact where much must fit, default where fingers press.</p>
    <div class="densities">${['default', 'comfortable', 'compact'].map((d) => `
      <div density="${d}" data-density="${d}">
        <div class="cap">${d}</div>
        <div class="group">
          <div class="row"><span class="grow">Codec</span><span class="val">H.264</span></div>
          <div class="row"><span class="grow">State</span><span class="badge on">Running</span></div>
          <div class="row"><span class="grow">Action</span><button class="pill small">Restart</button></div>
        </div>
        <div class="wrap"><button class="pill primary">Save</button><button class="pill icon" aria-label="Refresh">${icon('refresh')}</button></div>
      </div>`).join('')}
    </div>
    <h2>Contrast</h2>
    <p class="lead-text">How far a strip stands off from the pocket cut into it, as an attribute on any element: <code>contrast="default"</code>, <code>"strong"</code>, <code>"high"</code>. In the dark theme the default step is faint; strong and high lift the strips and the faces of the controls, the pocket keeps the colour of the surface. The light theme has a clear step as it is and does not change. Put it on <code>&lt;html&gt;</code> for a whole app.</p>
    <div class="densities">${['default', 'strong', 'high'].map((c) => `
      <div contrast="${c}" data-contrast="${c}">
        <div class="cap">${c}</div>
        <div class="group">
          <div class="row"><span class="grow">Codec</span><ak-select label="Codec" value="h264"><option value="h264">H.264</option><option value="h265">H.265</option></ak-select></div>
          <div class="row"><span class="grow">Sound</span><ak-switch label="Sound" checked></ak-switch></div>
          <div class="row"><span class="grow">State</span><span class="badge on">Running</span></div>
          <button class="row"><span class="cut start"><span class="go">${icon('refresh')}</span></span><span class="grow">Restart</span><span class="cut end"><span class="go">${icon('next')}</span></span></button>
        </div>
      </div>`).join('')}
    </div>
    <h2>Motion</h2>
    <p class="lead-text">An animation says where something comes from or where it went. Three durations (<code>--t1</code> 120 ms for a press, <code>--t2</code> 200 ms for something that appears, <code>--t3</code> 320 ms for a whole view) and three curves (<code>--ease</code>, <code>--ease-out</code>, <code>--ease-spring</code>). A user who asked the system for less motion gets none; <code>motion="off"</code> on an element does the same.</p>
    <div class="wrap"><button class="pill" id="replay">Play again</button></div>
    <div class="group stagger" id="motion">
      <div class="row"><span class="grow">.stagger</span><span class="val">children appear one after the other</span></div>
      <div class="row"><span class="grow">.in</span><span class="val">one thing appears: fades and rises</span></div>
      <div class="row"><span class="grow">.pop</span><span class="val">a small thing appears: fades and grows</span></div>
      <div class="row"><span class="grow">Pills</span><span class="val">give way when pressed</span></div>
    </div>`;
}

function table(title, rows, cols) {
  if (!rows || !rows.length) return '';
  return `<h2>${title}</h2><table class="api"><thead><tr>${cols.map((c) => `<th>${c[0]}</th>`).join('')}</tr></thead><tbody>${rows
    .map((r) => `<tr>${cols.map((c) => `<td>${esc(c[1](r))}</td>`).join('')}</tr>`)
    .join('')}</tbody></table>`;
}

const shownStates = (d) => (demos[d.tag] || [])
  .map((m, i) => `<section class="demo" data-demo="${i}"><header>${esc(m.title)}${m.note ? `<small>${esc(m.note)}</small>` : ''}</header><div class="stage">${m.html}<output></output></div><pre>${esc(m.html)}</pre></section>`)
  .join('');

function componentPage(d) {
  return `
    <h1><code>&lt;${d.tag}&gt;</code></h1>
    <p class="lead-text">${esc(d.purpose)}</p>
    <div class="wrap"><span class="badge">Level: ${esc(d.level)}</span><span class="badge">Crate: ${esc(d.crate || 'none')}</span></div>
    <h2>States</h2>${shownStates(d)}
    ${apiTables(d)}`;
}

/** All elements on one page: each with its states, and its description folded away. */
function elementsPage() {
  const list = all.map((c) => c.describe).filter((d) => d.kind === 'element');
  return `
    <h1>Elements</h1>
    <p class="lead-text">Small controls without a shadow root, styled by the design stylesheet. All follow <code>density</code> and the motion tokens, all work with the keyboard. Besides the tags: <code>toast()</code>, <code>confirmDialog()</code>, <code>data-tip</code> for a tooltip and <code>data-confirm</code> for a button that must be pressed twice.</p>
    <nav class="wrap toc" aria-label="Elements">${list.map((d) => `<a class="pill tiny" href="#elements/${d.tag}">${d.tag.slice(3)}</a>`).join('')}</nav>
    ${list.map((d) => `
      <section class="element" id="el-${d.tag}">
        <h2><code>&lt;${d.tag}&gt;</code></h2>
        <p class="lead-text">${esc(d.purpose)}</p>
        ${shownStates(d)}
        <details><summary>Attributes, properties, events, keyboard</summary>${apiTables(d)}</details>
      </section>`).join('')}`;
}

function apiTables(d) {
  return `
    ${table('Attributes', d.attributes, [['Name', (r) => r.name], ['Type', (r) => r.type + (r.default ? ` = ${r.default}` : '')], ['', (r) => r.description]])}
    ${table('Properties', d.properties, [['Name', (r) => r.name], ['Type', (r) => r.type], ['', (r) => r.description]])}
    ${table('Methods', d.methods, [['Name', (r) => r.name], ['Returns', (r) => r.returns || ''], ['', (r) => r.description]])}
    ${table('Events', d.events, [['Name', (r) => r.name], ['Detail', (r) => r.detail || ''], ['', (r) => r.description]])}
    ${table('Routes', d.routes, [['Path', (r) => `${r.method} ${r.path}`], ['', () => ''], ['Answer', (r) => r.answer]])}
    ${table('Slots', d.slots, [['Name', (r) => r.name], ['', () => ''], ['', (r) => r.description]])}
    <h2>Keyboard</h2><p class="lead-text">${esc(d.keyboard)}</p>`;
}

const pages = [{ id: 'design', name: 'Design', html: designPage }, { id: 'elements', name: 'Elements', html: elementsPage }, ...all.filter((c) => c.describe.kind !== 'element').map((c) => ({ id: c.describe.tag, name: c.describe.tag, html: () => componentPage(c.describe) }))];

/** The list at the left: the pages, and under "Elements" each element. The current one is marked. */
function paintSide(page, part) {
  const link = (href, text, on, cls = '') => `<a href="#${href}"${cls ? ` class="${cls}"` : ''}${on ? ' aria-current="true"' : ''}>${esc(text)}</a>`;
  const elements = all.map((c) => c.describe).filter((d) => d.kind === 'element');
  const components = pages.filter((p) => p.id.startsWith('ak-'));
  document.getElementById('side').innerHTML = link('design', 'Design', page.id === 'design')
    + '<h3>Elements</h3>' + link('elements', 'All elements', page.id === 'elements' && !part)
    + elements.map((d) => link(`elements/${d.tag}`, d.tag, page.id === 'elements' && part === d.tag, 'in')).join('')
    + '<h3>Components</h3>' + components.map((p) => link(p.id, p.name, p === page, 'in')).join('');
  document.querySelector('#side [aria-current]')?.scrollIntoView({ block: 'nearest' });
}

// The list follows the screen: on the elements page the element at the top of the view is the
// marked one. After a press on the list the pressed one stays marked until the user scrolls.
let held = false;
let asked = 0;
function follow() {
  asked = 0;
  if (held || shownPage?.id !== 'elements') return;
  const view = document.querySelector('.scroll');
  const top = view.getBoundingClientRect().top + 90;
  const end = view.scrollTop + view.clientHeight >= view.scrollHeight - 2;
  const parts = [...document.querySelectorAll('section.element')];
  const at = end ? parts.at(-1) : parts.filter((s) => s.getBoundingClientRect().top <= top).at(-1);
  const href = at ? `#elements/${at.id.slice(3)}` : '#elements';
  const now = document.querySelector('#side [aria-current]');
  if (now?.getAttribute('href') === href) return;
  now?.removeAttribute('aria-current');
  const next = [...document.querySelectorAll('#side a')].find((a) => a.getAttribute('href') === href);
  next?.setAttribute('aria-current', 'true');
  next?.scrollIntoView({ block: 'nearest' });
}
document.querySelector('.scroll').addEventListener('scroll', () => { asked ||= requestAnimationFrame(follow); }, { passive: true });
for (const kind of ['wheel', 'touchmove', 'pointerdown', 'keydown']) document.querySelector('.scroll').addEventListener(kind, (e) => { if (!e.target.closest?.('#side')) held = false; }, { passive: true });

let shownPage = null;
function show() {
  // "#elements/ak-select" is the elements page, scrolled to that element.
  const [id, part] = (decodeURIComponent(location.hash.slice(1)) || 'design').split('/');
  const page = pages.find((p) => p.id === id) || pages[0];
  paintSide(page, part);
  held = !!part;
  if (page === shownPage && part) return document.getElementById(`el-${part}`)?.scrollIntoView({ behavior: 'smooth', block: 'start' });
  shownPage = page;
  document.getElementById('page').innerHTML = page.html();
  document.getElementById('tabs').innerHTML = pages.map((p) => `<a class="pill small" href="#${p.id}"${p === page ? ' aria-pressed="true" aria-current="page"' : ''}>${esc(p.name)}</a>`).join('');
  // Colours are set from script: the camera's policy forbids style attributes in markup.
  document.querySelectorAll('[data-token]').forEach((el) => { el.style.background = `var(${el.dataset.token})`; });
  document.querySelector('.scroll').scrollTop = 0;
  if (part) document.getElementById(`el-${part}`)?.scrollIntoView({ block: 'start' });
}

// What a component reports is written next to it, so every hook can be seen working.
document.addEventListener('change', (e) => {
  const out = e.target.closest?.('.stage')?.querySelector(':scope > output');
  if (out && e.detail !== undefined) out.textContent = 'change: ' + JSON.stringify(e.detail);
});
document.addEventListener('select', (e) => {
  const out = e.target.closest?.('.stage')?.querySelector(':scope > output');
  if (out && typeof e.detail === 'string') out.textContent = 'select: ' + e.detail;
});
document.addEventListener('close', (e) => {
  const out = e.target.closest?.('.stage')?.querySelector(':scope > output');
  if (out && e.target.localName === 'ak-dialog') out.textContent = 'close: ' + JSON.stringify(e.detail);
});
document.addEventListener('command', (e) => {
  const out = e.target.closest?.('.stage')?.querySelector(':scope > output');
  if (out) out.textContent = 'command: ' + JSON.stringify(e.detail);
});
document.addEventListener('statechange', (e) => {
  const out = e.target.closest?.('.stage')?.querySelector(':scope > output');
  if (out) out.textContent = 'statechange: ' + JSON.stringify(e.detail);
});
document.addEventListener('click', (e) => {
  const png = e.target.closest?.('[data-chart-png]');
  if (png) {
    document.getElementById(png.dataset.chartPng).png({ title: 'Objects per quarter of an hour' }).then((blob) => {
      const img = document.getElementById('c-png');
      if (img.src) URL.revokeObjectURL(img.src);
      img.src = URL.createObjectURL(blob);
      img.dataset.bytes = String(blob.size);
      img.hidden = false;
    });
    return;
  }
  const tint = e.target.closest?.('[data-filter]');
  if (tint) {
    const live = document.getElementById(tint.dataset.filter);
    live.filterSettings = live.filterSettings ? null : { tint: '#ffd75c' };
    return;
  }
  const b = e.target.closest?.('[data-live]');
  if (b) document.getElementById(b.dataset.live).play();
});
// The draw example: the tool, the buttons, and shapes to start with.
document.addEventListener('change', (e) => {
  if (e.target.id === 'drawtool') document.getElementById('draw').setAttribute('tool', e.detail);
});
document.addEventListener('click', (e) => {
  const b = e.target.closest?.('[data-draw]');
  if (b) document.getElementById('draw')[b.dataset.draw]();
});
function presetDraw() {
  const bends = document.getElementById('bends');
  if (bends && !bends.value.length) bends.value = [{ id: 'road', type: 'line', points: [[0.1, 0.7], [0.45, 0.4], [0.9, 0.5]], dir: 1, label: 'Road' }];
  const shown = document.getElementById('shown');
  if (shown && !shown.value.length) shown.value = [
    { type: 'rect', x: 0.08, y: 0.15, w: 0.3, h: 0.5, label: 'Door', notes: { bottom: { text: 'Open', tone: 'warn' }, right: '3 today' } },
    { type: 'polygon', points: [[0.5, 0.2], [0.9, 0.3], [0.85, 0.8], [0.55, 0.7]], label: 'Parking', color: '#64d2ff', fill: true },
    { type: 'line', points: [[0.1, 0.85], [0.45, 0.9]], dir: 1, label: 'Count', color: '#5ed88a' },
    { type: 'point', x: 0.7, y: 0.1, color: '#ff6961' },
  ];
}
// After the page has been built: this listener is registered before the one that builds it.
addEventListener('hashchange', () => setTimeout(presetDraw));
setTimeout(presetDraw);
// The live picture that shows figures of an app gets them when its page is drawn.
function presetFigures() {
  const figured = document.getElementById('figured');
  if (figured && !figured.figures.length) figured.figures = [{ label: 'Pictures read', value: 25, unit: '/s' }, { label: 'Lines found', value: 3 }, { label: 'Reading a line', value: 5.4, unit: 'ms' }];
}
addEventListener('hashchange', () => setTimeout(presetFigures));
setTimeout(presetFigures);
// The layer that is not zoomed: a cross at the middle of the mark (0.41, 0.45 of the picture),
// drawn in pixels of the screen for the part of the picture that is seen.
function presetSurface() {
  const live = document.getElementById('surfaced');
  const canvas = live?.querySelector('canvas');
  if (!canvas || canvas.dataset.wired) return;
  canvas.dataset.wired = '1';
  const draw = () => {
    const { view } = live.size;
    const ratio = devicePixelRatio || 1;
    canvas.width = Math.round(canvas.clientWidth * ratio);
    canvas.height = Math.round(canvas.clientHeight * ratio);
    const x = Math.round(((0.41 - view.x) / view.w) * canvas.width) + 0.5;
    const y = Math.round(((0.45 - view.y) / view.h) * canvas.height) + 0.5;
    const c = canvas.getContext('2d');
    c.strokeStyle = '#ffd75c';
    c.lineWidth = 1;
    c.beginPath();
    c.moveTo(x - 14 * ratio, y);
    c.lineTo(x + 14 * ratio, y);
    c.moveTo(x, y - 14 * ratio);
    c.lineTo(x, y + 14 * ratio);
    c.stroke();
    canvas.dataset.at = `${x / ratio},${y / ratio}`;
  };
  live.addEventListener('resize', draw);
  draw();
}
addEventListener('hashchange', () => setTimeout(presetSurface));
setTimeout(presetSurface);
// The charts get their figures when their page is drawn. The figures are worked out, not drawn
// by chance, so the checks can count on them.
function presetCharts() {
  const one = document.getElementById('c-one');
  if (!one || one.data.x.length) return;
  const day = Date.UTC(2026, 11, 9, 0, 0);
  const wave = (i, n, phase = 0) => Math.max(0, Math.sin(((i + phase) / n) * Math.PI * 2 - 1.6)) ** 1.5;
  const noise = (i, k) => ((i * 2654435761 + k * 40503) >>> 0) % 100 / 100;
  const hours = Array.from({ length: 24 }, (_, i) => day + i * 3600e3);
  const classes = [['Human', 60], ['Car', 110], ['Bike', 22], ['Truck', 14]];
  const perHour = classes.map(([label, top], k) => ({ id: label.toLowerCase(), label, values: hours.map((_, i) => Math.round(top * (0.08 + wave(i, 24, k)) + noise(i, k) * top * 0.1)) }));
  one.data = { x: hours, series: [perHour[0]] };
  for (const el of document.querySelectorAll('#c-one, #c-stack, #c-line, #c-area, #c-compare, #c-many, #c-loading')) el.setAttribute('time-zone', 'UTC');
  const stack = document.getElementById('c-stack');
  const quarters = Array.from({ length: 96 }, (_, i) => day + i * 900e3);
  stack.data = { x: quarters, series: classes.map(([label, top], k) => ({ id: label.toLowerCase(), label, values: quarters.map((_, i) => Math.round((top / 4) * (0.08 + wave(i, 96, k * 3)) + noise(i, k) * top * 0.03)) })) };
  const out = document.getElementById('c-stack-out');
  for (const name of ['rangechange', 'serieschange', 'pick']) stack.addEventListener(name, (e) => { out.textContent = `${name}: ${JSON.stringify(e.detail)}`; });
  document.getElementById('c-side').data = { x: ['North gate', 'South gate', 'Car park', 'Ramp'], series: [{ id: 'in', label: 'In', values: [420, 310, 180, 95] }, { id: 'out', label: 'Out', values: [390, 335, 160, 120] }] };
  document.getElementById('c-line').data = { x: hours, series: [{ id: 'avg', label: 'Average', values: hours.map((_, i) => (i === 3 || i === 4 ? null : 32 + 9 * Math.sin(i / 3.2) + noise(i, 1) * 3)) }, { id: 'v85', label: 'V85', values: hours.map((_, i) => (i === 3 || i === 4 ? null : 44 + 11 * Math.sin(i / 3.2) + noise(i, 2) * 4)) }] };
  document.getElementById('c-area').data = { x: hours, series: perHour.slice(0, 3) };
  const cmp = document.getElementById('c-compare');
  cmp.data = { x: hours, series: [{ id: 'today', label: 'Today', values: perHour[1].values }] };
  cmp.compare = { label: 'Yesterday', x: hours.map((t) => t - 86400e3), values: perHour[1].values.map((v, i) => Math.round(v * (0.75 + noise(i, 7) * 0.4))), color: '#ffb340' };
  const many = document.getElementById('c-many');
  const week = Array.from({ length: 2016 }, (_, i) => day - 6 * 86400e3 + i * 300e3);
  many.format = (v) => `${Math.round(v)} obj`;
  many.data = { x: week, series: [{ id: 'all', label: 'Objects', values: week.map((_, i) => Math.round(40 * (0.05 + wave(i % 288, 288)) * (0.6 + 0.4 * noise(Math.floor(i / 288), 3)) + noise(i, 5) * 4)) }] };
}
addEventListener('hashchange', () => setTimeout(presetCharts));
setTimeout(presetCharts);
// The buttons of the overlay examples.
document.addEventListener('click', async (e) => {
  const b = e.target.closest?.('button');
  if (!b) return;
  const out = b.closest('.stage')?.querySelector(':scope > output');
  if (b.dataset.open) document.getElementById(b.dataset.open).open();
  else if ('ask' in b.dataset) out.textContent = 'answer: ' + (await confirmDialog('The picture stops for a few seconds.', { title: 'Restart the app?', ok: 'Restart' }));
  else if (b.dataset.said) { out.textContent = b.dataset.said; toast(b.dataset.said, { kind: 'ok' }); }
  else if (b.dataset.toast === 'undo') toast('Rule deleted', { action: { label: 'Undo', run: () => toast('Rule is back', { kind: 'ok' }) } });
  else if (b.dataset.toast === 'bad') toast('The camera did not take the setting', { kind: 'bad' });
  else if ('toast' in b.dataset) toast('Saved', { kind: b.dataset.toast });
});
document.addEventListener('error', (e) => {
  const out = e.target.closest?.('.stage')?.querySelector(':scope > output');
  if (out && typeof e.detail === 'string') out.textContent = 'error: ' + e.detail;
});

const themeButton = document.getElementById('theme');
function paintTheme() {
  const light = document.documentElement.getAttribute('data-theme') === 'light';
  themeButton.setAttribute('aria-pressed', String(light));
}
themeButton.addEventListener('click', () => {
  const light = document.documentElement.getAttribute('data-theme') !== 'light';
  if (light) document.documentElement.setAttribute('data-theme', 'light');
  else document.documentElement.removeAttribute('data-theme');
  try { localStorage.setItem('acapkit.theme', light ? 'light' : 'dark'); } catch { /* storage is off */ }
  paintTheme();
});

// Plays the appearing of the motion example again: the animation restarts when the class returns.
document.addEventListener('click', (e) => {
  if (!e.target.closest?.('#replay')) return;
  const box = document.getElementById('motion');
  box.classList.remove('stagger');
  box.offsetWidth; // the browser must see the class gone before it comes back
  box.classList.add('stagger');
});

addEventListener('hashchange', show);
paintTheme();
show();

// The demo with insight starts with a choice that has key values.
function preset() {
  const el = document.getElementById('insight');
  if (el && !el.value) el.value = { topic: 'tnsaxis:Storage/Alert', filter: { 'tnsaxis:topic0': 'Storage', 'tnsaxis:topic1': 'Alert', disk_id: 'SD_DISK', alert: true, temperature: null } };
}
addEventListener('hashchange', preset);
preset();
