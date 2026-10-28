// The examples' data files (the wind's GRIB2, the mall's GeoJSON, a glTF model) bundled as the app's assets
const { getDefaultConfig } = require('expo/metro-config');

const config = getDefaultConfig(__dirname);

config.resolver.assetExts.push('grib2', 'geojson', 'glb');

module.exports = config;
