#!/usr/bin/env perl
# Print the host ids that a JSON file holds under the keys the Claude and
# ChatGPT adapters read, one per line. live-ids.sh calls it through
# keyed_ids; docs/security.md lists the keys.
#
# Usage: perl keyed-ids.pl [--record] FILE
#
# Keys and the values they yield:
#   slug                     a UUID or a 22-character slug
#   version, base_version    a UUID or a version of the form <digits>-<hex>
#   host_id, project_id,
#   version_id, deployment_id
#                            an id of 8 to 200 letters, digits and `_~.-`
#                            that holds a digit
#   id                       the same, but only in an object that also holds
#                            project_id, version_id, deployment_id,
#                            current_live_url or current_user_role: a Site,
#                            a Site version or a deployment
# With --record, every string under `host_id` or `address`, at any depth and
# of any shape, is printed as well.
#
# The file may hold several JSON documents one after another, and a string
# that itself holds JSON, as an MCP tool result's text does, is read too.
# When the file is not JSON, the keyed string values are found by pattern.
use strict;
use warnings;
use JSON::PP ();

my $record = 0;
if (@ARGV && $ARGV[0] eq '--record') { $record = 1; shift @ARGV; }
my $file = shift @ARGV or die "usage: keyed-ids.pl [--record] FILE\n";
open my $fh, '<:raw', $file or die "keyed-ids.pl: cannot read $file\n";
my $text = do { local $/; <$fh> };
close $fh;

my $uuid = qr/^[0-9A-Fa-f]{8}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{4}-[0-9A-Fa-f]{12}$/;
my %shape = (
  slug => sub { $_[0] =~ $uuid || $_[0] =~ /^[A-Za-z0-9]{22}$/ },
  version => sub { $_[0] =~ $uuid || $_[0] =~ /^[0-9]+-[0-9A-Fa-f]{4,}$/ },
);
$shape{base_version} = $shape{version};
my $plugin = sub { $_[0] =~ /^[A-Za-z0-9_~.-]{8,200}$/ && $_[0] =~ /[0-9]/ };
$shape{$_} = $plugin for qw(host_id project_id version_id deployment_id);
my @id_context = qw(project_id version_id deployment_id current_live_url current_user_role);

my %out;
sub emit { my ($v) = @_; $out{$v} = 1 if defined $v && !ref $v && length $v; }

sub strings {
  my ($v) = @_;
  if (ref $v eq 'HASH') { strings($_) for values %$v; }
  elsif (ref $v eq 'ARRAY') { strings($_) for @$v; }
  elsif (defined $v && !ref $v) { emit($v); }
}

my $depth = 0;
sub walk {
  my ($v) = @_;
  return if $depth > 64;
  $depth++;
  if (ref $v eq 'HASH') {
    for my $k (keys %$v) {
      my $x = $v->{$k};
      if ($record && ($k eq 'host_id' || $k eq 'address')) { strings($x); }
      if (defined $x && !ref $x) {
        if ($shape{$k} && $shape{$k}->($x)) { emit($x); }
        elsif ($k eq 'id' && $plugin->($x) && grep { exists $v->{$_} } @id_context) { emit($x); }
      }
      walk($x);
    }
  } elsif (ref $v eq 'ARRAY') {
    walk($_) for @$v;
  } elsif (defined $v && !ref $v && $v =~ /^\s*[\[{]/) {
    my $inner = eval { JSON::PP->new->decode($v) };
    walk($inner) if ref $inner;
  }
  $depth--;
}

binmode STDOUT, q(:encoding(UTF-8));
my $json = JSON::PP->new->utf8;
my $parsed = eval {
  $json->incr_parse($text);
  while (my $doc = $json->incr_parse) { walk($doc); }
  die "trailing text\n" if $json->incr_text =~ /\S/;
  1;
};
unless ($parsed) {
  # Not JSON: take keyed string values, quoted plainly or inside a JSON
  # string, by pattern.
  utf8::decode($text);
  my $keys = join '|', sort keys %shape;
  while ($text =~ /\\?"($keys)\\?"\s*:\s*\\?"([^"\\]+)\\?"/g) {
    emit($2) if $shape{$1}->($2);
  }
  if ($record) {
    while ($text =~ /"(?:host_id|address)"\s*:\s*"([^"]*)"/g) { emit($1); }
  }
}
print "$_\n" for sort keys %out;
