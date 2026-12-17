"""What show.py and errors.py share: an item's content as text, however it was saved."""
import json


def text(content):
    """The text of a saved `Content`: its `text`, its `blocks` joined, or the start of the JSON."""
    if isinstance(content, dict):
        if 'text' in content:
            return content['text']
        if 'blocks' in content:
            return ' | '.join(text(block) for block in content['blocks'])
    return json.dumps(content)[:200]
