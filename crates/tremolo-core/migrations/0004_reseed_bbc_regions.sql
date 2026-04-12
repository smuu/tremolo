-- Remove old articles and sources
DELETE FROM articles WHERE source_id IN ('bbc', 'dw');
DELETE FROM sources WHERE id IN ('bbc', 'dw');

-- Seed BBC region-specific feeds
INSERT INTO sources (id, name, feed_url, region, default_topics, poll_interval_s)
VALUES
    ('bbc-world',          'BBC News - World',          'https://feeds.bbci.co.uk/news/world/rss.xml',                NULL,             '{world}',       300),
    ('bbc-africa',         'BBC News - Africa',         'https://feeds.bbci.co.uk/news/world/africa/rss.xml',         'africa',         '{world}',       300),
    ('bbc-asia',           'BBC News - Asia',           'https://feeds.bbci.co.uk/news/world/asia/rss.xml',           'asia',           '{world}',       300),
    ('bbc-europe',         'BBC News - Europe',         'https://feeds.bbci.co.uk/news/world/europe/rss.xml',         'europe',         '{world}',       300),
    ('bbc-middle-east',    'BBC News - Middle East',    'https://feeds.bbci.co.uk/news/world/middle_east/rss.xml',    'middle-east',    '{world}',       300),
    ('bbc-latin-america',  'BBC News - Latin America',  'https://feeds.bbci.co.uk/news/world/latin_america/rss.xml',  'latin-america',  '{world}',       300),
    ('bbc-us-canada',      'BBC News - US & Canada',    'https://feeds.bbci.co.uk/news/world/us_and_canada/rss.xml',  'north-america',  '{world}',       300),
    ('bbc-australia',      'BBC News - Australia',      'https://feeds.bbci.co.uk/news/world/australia/rss.xml',       'oceania',        '{world}',       300),
    ('bbc-technology',     'BBC News - Technology',     'https://feeds.bbci.co.uk/news/technology/rss.xml',            NULL,             '{technology}',  300),
    ('bbc-business',       'BBC News - Business',       'https://feeds.bbci.co.uk/news/business/rss.xml',              NULL,             '{business}',    300),
    ('bbc-science',        'BBC News - Science',        'https://feeds.bbci.co.uk/news/science_and_environment/rss.xml', NULL,           '{science}',     300)
ON CONFLICT (id) DO NOTHING;
