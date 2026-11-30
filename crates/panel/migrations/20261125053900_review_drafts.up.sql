-- Replies to a GBP's reviews, written for its owner, one a review; none is Google's (docs/ARCHITECTURE.md, Replies to reviews).
CREATE TABLE review_drafts (
	gmb_id INTEGER NOT NULL REFERENCES gmbs (id),
	-- Google's id of the review
	review_id TEXT NOT NULL,
	body TEXT NOT NULL CHECK (body != '' AND octet_length(body) <= 4096),
	-- the review's text as it was written to; NULL, stars alone
	answers TEXT,
	PRIMARY KEY (gmb_id, review_id)
) STRICT;
