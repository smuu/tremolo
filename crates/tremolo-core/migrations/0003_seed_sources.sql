INSERT INTO sources (id, name, feed_url, region, default_topics, poll_interval_s)
VALUES
    ('bbc', 'BBC News', 'https://feeds.bbci.co.uk/news/rss.xml', 'eu', '{world}', 300),
    ('dw', 'Deutsche Welle', 'https://rss.dw.com/xml/rss-en-all', 'eu', '{world}', 300)
ON CONFLICT (id) DO NOTHING;
