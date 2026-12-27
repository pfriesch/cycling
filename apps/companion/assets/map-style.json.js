{
  "version": 8,
  "name": "OpenStreetMap",
  "sources": {
    "openstreetmap": {
      "type": "raster",
      "tiles": ["https://tile.openstreetmap.org/{z}/{x}/{y}.png"],
      "tileSize": 256,
      "attribution": "© OpenStreetMap contributors",
      "maxzoom": 19
    }
  },
  "layers": [
    {
      "id": "openstreetmap",
      "type": "raster",
      "source": "openstreetmap"
    }
  ]
}
