INSERT INTO sources (id, name, feed_url, region, default_topics, poll_interval_s, enabled)
VALUES ('demo-satire', 'Demo Satire News', 'https://localhost/demo', NULL, '{satire}', 10, false)
ON CONFLICT (id) DO NOTHING;
