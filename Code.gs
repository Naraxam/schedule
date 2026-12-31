// Employee Scheduler bridge.
//
// Lets the desktop app read and write two spreadsheets through this script.
// Anyone holding the bridge key can use it, but only on these two spreadsheets.
//
// Paste the links of existing spreadsheets, or leave them blank and setup()
// creates new ones.

const DATA_SHEET = '';     // the web app's "Employee Scheduler Data"
const PUBLISH_SHEET = '';  // the schedule employees see

const BRIDGE_VERSION = 1;

/** Run this once from the editor. Run it again to see the key, or after changing a link above. */
function setup() {
  const props = PropertiesService.getScriptProperties();
  if (!props.getProperty('BRIDGE_KEY')) props.setProperty('BRIDGE_KEY', makeKey_());

  const data = prepareBook_(props, 'DATA_ID', DATA_SHEET, 'Employee Scheduler Data', 'Employees');
  const publish = prepareBook_(props, 'PUBLISH_ID', PUBLISH_SHEET, 'Employee Schedule', 'Not published yet');
  if (data === publish) throw new Error('DATA_SHEET and PUBLISH_SHEET must be two different spreadsheets.');
  props.setProperties({ DATA_ID: data, PUBLISH_ID: publish });

  console.log('Data sheet:         https://docs.google.com/spreadsheets/d/' + data + '/edit');
  console.log('Published schedule: https://docs.google.com/spreadsheets/d/' + publish + '/edit');
  console.log('Bridge key (keep it private): ' + props.getProperty('BRIDGE_KEY'));
}

/** Run this if the key leaks. Every PC then needs the new key. */
function replaceKey() {
  PropertiesService.getScriptProperties().setProperty('BRIDGE_KEY', makeKey_());
  setup();
}

function makeKey_() {
  return (Utilities.getUuid() + Utilities.getUuid()).replace(/-/g, '');
}

function prepareBook_(props, property, link, title, firstTab) {
  if (link) {
    const match = link.match(/\/d\/([\w-]{20,})/) || link.match(/^([\w-]{20,})$/);
    if (!match) throw new Error('Not a Google Sheets link: ' + link);
    Sheets.Spreadsheets.get(match[1], { fields: 'spreadsheetId' }); // fails if it can't be opened
    return match[1];
  }
  const saved = props.getProperty(property);
  if (saved) return saved;
  const id = Sheets.Spreadsheets.create({
    properties: { title: title },
    sheets: [{ properties: { title: firstTab } }]
  }).spreadsheetId;
  props.setProperty(property, id); // saved now, so a later failure can't create it twice
  return id;
}

/** The desktop app's only way in. The key travels in the body, never in the URL. */
function doPost(e) {
  try {
    const request = JSON.parse(e.postData.contents);
    const props = PropertiesService.getScriptProperties();
    const key = props.getProperty('BRIDGE_KEY');
    if (!key) return reply_({ error: 'The bridge isn\'t set up yet. Run setup() in the script editor.' });
    if (!sameText_(request.key, key)) return reply_({ denied: true });
    return reply_({ result: handle_(request, props) });
  } catch (err) {
    return reply_({ error: String((err && err.message) || err) });
  }
}

function handle_(request, props) {
  const books = { data: props.getProperty('DATA_ID'), publish: props.getProperty('PUBLISH_ID') };
  if (request.action === 'hello') {
    return {
      version: BRIDGE_VERSION,
      email: Session.getEffectiveUser().getEmail(),
      data: describe_(books.data),
      publish: describe_(books.publish)
    };
  }
  if (!request.book || (request.book !== books.data && request.book !== books.publish)) {
    throw new Error('This bridge isn\'t set up for that spreadsheet. Connect again to pick up the current ones.');
  }
  switch (request.action) {
    case 'info':
      return info_(request.book);
    case 'read':
      return read_(request.book, request.ranges);
    case 'snapshot': { // info plus the rows of whichever listed tabs exist, in one trip
      const info = info_(request.book);
      const titles = (info.sheets || []).map(s => s.properties.title);
      const ranges = request.ranges.filter((r, i) => titles.includes(request.tabs[i]));
      return { info: info, values: ranges.length ? read_(request.book, ranges) : {} };
    }
    case 'batch':
      Sheets.Spreadsheets.batchUpdate({ requests: request.requests }, request.book);
      return {};
  }
  throw new Error('Unknown action. The bridge script may be older than the desktop app.');
}

function describe_(id) {
  return { id: id, title: Sheets.Spreadsheets.get(id, { fields: 'properties.title' }).properties.title };
}

function info_(id) {
  return Sheets.Spreadsheets.get(id, {
    fields: 'sheets(properties(sheetId,title),protectedRanges(description))'
  });
}

function read_(id, ranges) {
  return Sheets.Spreadsheets.Values.batchGet(id, {
    ranges: ranges,
    valueRenderOption: 'UNFORMATTED_VALUE',
    dateTimeRenderOption: 'SERIAL_NUMBER'
  });
}

/** Compares without stopping at the first difference. */
function sameText_(given, expected) {
  if (typeof given !== 'string' || given.length !== expected.length) return false;
  let diff = 0;
  for (let i = 0; i < expected.length; i++) diff |= given.charCodeAt(i) ^ expected.charCodeAt(i);
  return diff === 0;
}

function reply_(body) {
  return ContentService.createTextOutput(JSON.stringify(body)).setMimeType(ContentService.MimeType.JSON);
}
