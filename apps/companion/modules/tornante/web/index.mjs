// The web preview shows the companion without Bluetooth, sync or FIT sharing.
export async function* changes() { yield 0; }

export async function look() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function unpair() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function pass() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function hold() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function upload() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function reportUploaded() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function note() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function findComputer() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function cloud() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function scan() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function joinNetwork() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function forget() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function readDevice() {
  return { paired: false, again: false, sheet: false, connected: false, ready: false, status: "Not Connected", ink: "-exact-secondary-label", line: "Bluetooth needs the iPhone app", failed: false, rides: "", workout: "" };
}

export async function readRides() {
  return { indexing: false, rides: [] };
}

export async function readToday() {
  return { planned: false, name: "", detail: "" };
}

export async function readWifi() {
  return { configured: false, ssid: "", state: "Off", ink: "-exact-secondary-label", bars: 0, signal: "", networks: [] };
}

export async function readProfile() {
  return { rider: { sex: "", birth: "", height: 0, weight: 0, maxHr: 0, ftp: 0, lthr: 0 }, bikes: [], modes: [], activeMode: "" };
}

export async function readStatus() {
  return { device: "", firmware: "", serial: "", battery: 0, batteryText: "", ftp: 0, lthr: 0, mode: "", volatile: false, indexing: false, clear: "", media: [] };
}

export async function readCourse() {
  return { loaded: false, name: "", distance: "", points: 0, store: "" };
}

export async function readHistory() {
  return { rides: [], empty: false };
}

export async function readStats() {
  return { label: "", rides: 0, days: 0, time: "", distance: "", ascent: "", calories: "", tss: "", avgTss: "", avgDistance: "", hasFtp: false };
}

export async function readCalendar() {
  return { title: "", offset: 0, canNext: false, days: [] };
}

export async function readPmc() {
  return { hasData: false, note: "", tss: "", ctl: "", atl: "", tsb: "", ctlLine: "", atlLine: "", tsbLine: "", startLabel: "", midLabel: "", endLabel: "" };
}

export async function readAnalysis() {
  return { id: "", title: "", date: "", time: "", duration: "", distance: "", ascent: "", calories: "", avgPower: "", avgHeart: "", np: "", tss: "", ifactor: "", vi: "", wkg: "", hasPower: false, hasHeart: false, hasFtp: false, truncated: false, charts: [], powerZones: [], heartZones: [], powerCurve: [], heartCurve: [], route: [], mapLatitude: 0, mapLongitude: 0, mapZoom: 0 };
}

export async function readStory() {
  return { summary: "", highlights: [], light: { note: "", hasLight: false, hasTemperature: false, light: [], temperature: [], average: "", coolest: "", warmest: "" }, route: [], mapLatitude: 0, mapLongitude: 0, mapZoom: 0 };
}

export async function readExposure() {
  return { hasData: false, note: "", lines: [], stretches: [], rides: [] };
}

export async function readScreen() {
  return { revision: 0, changed: false, nodes: "", rootKind: 0, rowKind: 0, colKind: 0, stackKind: 0, leafKind: 0, hero: 0, leaves: [], tiles: [] };
}

export async function readMapCatalogue() {
  return { regions: [] };
}

export async function readAppSettings() {
  return { language: "", units: "", clock: "", temperature: "", navigation: "", cueStyle: "", water: "", theme: "", display: "", wheelMm: 0, wheelMode: "", chainrings: 0, sprockets: 0, modeName: "", modeColor: "", modeIcon: "", routeSurface: "", routeTraffic: "", routeCycleways: "" };
}

export async function readPlaces() {
  return { places: [] };
}

export async function readClimbs() {
  return { climbs: [] };
}

export async function readSensors() {
  return { searching: false, calibration: "", calibrationOffset: 0, calibrationFailure: "", sensors: [] };
}

export async function readNearby() {
  return { searching: false, sensors: [] };
}

export async function savePlace() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function deletePlace() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function useSavedPlace() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function saveClimb() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function deleteClimb() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function downloadClimbPlan() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function useClimbPlan() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function saveRider() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function saveBike() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function activateBike() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function removeBike() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function saveMode() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function activateMode() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function removeMode() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function saveModeSettings() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function loadCourse() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function uploadMap() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function downloadMap() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function requestNotificationForwarding() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function notificationSettings() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function sendTestNotification() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function clearCourse() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function clearRides() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function saveScreen() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function editScreen() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function resetScreen() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function saveSetting() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function searchForSensors() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function stopSensors() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function connectSavedSensor() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function forgetSavedSensor() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function calibratePowerMeter() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function resetFactory() {
  throw new Error("Bluetooth needs the iPhone app");
}

export async function downloadFit() {
  throw new Error("Bluetooth needs the iPhone app");
}

