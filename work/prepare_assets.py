from pathlib import Path
from PIL import Image
import json

root = Path(__file__).parent
metadata = {}
for file in (root/'assets').iterdir():
    if file.suffix.lower() in ['.jpg', '.gif']:
        with Image.open(file) as im:
            metadata[file.stem] = {'width': im.width, 'height': im.height, 'size': file.stat().st_size}
metadata['flower'] = {'width': 960, 'height': 540, 'size': (root/'assets'/'flower.mp4').stat().st_size}
(root/'asset-metadata.json').write_text(json.dumps(metadata), encoding='utf-8')
print('Read metadata for', len(metadata), 'embedded media')
