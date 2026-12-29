// The examples' data files bundled as the app's assets: the extensions Metro does not take by itself
const { getDefaultConfig } = require('expo/metro-config');

const config = getDefaultConfig(__dirname);

config.resolver.assetExts.push('grib2', 'geojson', 'glb', 'gpx', 'zip');

module.exports = config;
