CREATE TABLE smart_collections (
    id TEXT NOT NULL PRIMARY KEY,
    name TEXT NOT NULL,
    query TEXT NOT NULL CHECK (json_valid(query) AND json_type(query) = 'object')
) STRICT;
CREATE INDEX card_tags_by_tag ON card_tags(tag_id, card_id);
CREATE INDEX collection_cards_by_card ON collection_cards(card_id, collection_id);
