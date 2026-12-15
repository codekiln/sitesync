CREATE TABLE IF NOT EXISTS `rows` (
	`collection` text NOT NULL,
	`id` text NOT NULL,
	`member_id` text NOT NULL,
	`member_name` text DEFAULT '' NOT NULL,
	`data` text NOT NULL,
	`created_at` text NOT NULL,
	`updated_at` text NOT NULL,
	PRIMARY KEY(`collection`, `id`)
);
