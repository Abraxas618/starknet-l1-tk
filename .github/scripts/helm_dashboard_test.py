"""Tests of helm_dashboard.py. Run with `python3 -m unittest discover -s .github/scripts -p 'helm_dashboard_test.py'`."""

import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import helm_dashboard
from helm_dashboard import DashboardError, helm_dashboard as make

SCRIPT = Path(__file__).with_name("helm_dashboard.py")
# The source guide's sentences about the deployment, and the chart's for them, written out here
# rather than taken from the script, so a change to the script's text fails a test.
SOURCE_GUIDE_SENTENCES = [
    "The nodes are producer-0, producer-1, producer-2 and tx-simulator-0; the producers also serve "
    "the API.",
    "how many processes Prometheus scrapes. 7 for the nodes and the miners, 8 with the prover, 9 "
    "with the syncer too. Red below 7.",
    "every pod of the namespace starknet-pq.",
    "A producer sees the other two producers and the transaction simulator.",
    "their `target_tps` added up, zero when paused",
    "Yellow from 120, which is three blocks of 20 seconds at the default rate of 2 payments per "
    "second.",
]
CHART_GUIDE_SENTENCES = [
    "Each cluster runs a producer, `<release>-producer-0`, which also serves the API, and a "
    "transaction simulator, `<release>-simulator-0`. Every cluster has pods of the same names, so "
    "a row or a line is named by its location, the cluster's region, and its pod.",
    "how many processes Prometheus scrapes. 9 for three clusters: the producers, their miners and "
    "the transaction simulators, more with the prover and the syncer. Red below 9.",
    "every pod of the namespace starknet-l1, in every cluster.",
    "A producer sees the other producers and every cluster's transaction simulator.",
    "the sum of their shares of `target_tps`, zero when paused",
    "Yellow from 120, which is three blocks of 20 seconds at the default rate of 2 payments per "
    "second across all clusters.",
]
GUIDE = "Intro.\n\n" + "\n".join(SOURCE_GUIDE_SENTENCES)


def source(queries=("max by (pod) (spq_peers)",), legend="${labels.pod}", guide=GUIDE):
    """The smallest devnet dashboard the script accepts: a chart of `queries`, each with `legend`,
    the two numbers with thresholds it changes, the processes table and the guide."""
    return {
        "displayName": "Starknet L1 devnet",
        "annotations": {
            "eventAnnotations": [
                {
                    "displayName": "Pod crashes",
                    "filter": 'resource.labels.cluster_name="dev-01" AND '
                    'resource.labels.namespace_name="starknet-pq"',
                }
            ]
        },
        "mosaicLayout": {
            "tiles": [
                {
                    "widget": {
                        "title": "Processes reporting",
                        "scorecard": {
                            "thresholds": [{"value": 6.5, "color": "RED", "direction": "BELOW"}],
                            "timeSeriesQuery": {"prometheusQuery": "count(spq_info)"},
                        },
                    }
                },
                {
                    "widget": {
                        "title": "Simulator backlog",
                        "scorecard": {
                            "thresholds": [
                                {"value": 119.5, "color": "YELLOW", "direction": "ABOVE"}
                            ],
                            "timeSeriesQuery": {
                                "prometheusQuery": "sum(spq_tx_simulator_txs_pending)"
                            },
                        },
                    }
                },
                {
                    "widget": {
                        "title": "Processes",
                        "timeSeriesTable": {
                            "dataSets": [
                                {"timeSeriesQuery": {"prometheusQuery": "max by (pod) (spq_peers)"}}
                            ],
                            "columnSettings": [
                                {"column": "pod", "visible": True},
                                {"column": "value", "displayName": "Peers", "visible": True},
                            ],
                        },
                    }
                },
                {
                    "widget": {
                        "title": "Chart",
                        "xyChart": {
                            "dataSets": [
                                {
                                    "legendTemplate": legend,
                                    "timeSeriesQuery": {"prometheusQuery": query},
                                }
                                for query in queries
                            ]
                        },
                    }
                },
                {
                    "widget": {
                        "title": "Restarts",
                        "scorecard": {
                            "timeSeriesQuery": {
                                "prometheusQuery": "sum(kubernetes_io:container_restart_count"
                                '{namespace_name="starknet-pq"})'
                            }
                        },
                    }
                },
                {"widget": {"title": "Guide", "text": {"content": guide}}},
            ]
        },
    }


def widget(dashboard, title):
    tiles = dashboard["mosaicLayout"]["tiles"]
    [found] = [tile["widget"] for tile in tiles if tile["widget"]["title"] == title]
    return found


def chart_queries(dashboard):
    data_sets = widget(dashboard, "Chart")["xyChart"]["dataSets"]
    return [data_set["timeSeriesQuery"]["prometheusQuery"] for data_set in data_sets]


class HelmDashboardTest(unittest.TestCase):
    def test_puts_location_before_pod_in_every_grouping_that_names_pod(self):
        queries = [
            "max by (pod) (spq_peers)",
            "spq_pool_txs and on (pod) spq_info",
            "sum by (pod, message) (spq_messages)",
            "sum by (message) (spq_messages) / ignoring (message) spq_total",
            "max by (location, pod) (spq_peers)",
            "max by(pod) (spq_peers) and on  (pod) spq_info",
            "max BY (pod) (spq_peers)",
        ]
        self.assertEqual(
            chart_queries(make(source(queries=queries))),
            [
                "max by (location, pod) (spq_peers)",
                "spq_pool_txs and on (location, pod) spq_info",
                "sum by (location, pod, message) (spq_messages)",
                "sum by (message) (spq_messages) / ignoring (message) spq_total",
                "max by (location, pod) (spq_peers)",
                "max by (location, pod) (spq_peers) and on (location, pod) spq_info",
                "max BY (location, pod) (spq_peers)",
            ],
        )

    def test_names_the_location_before_the_pod_in_legends(self):
        dashboard = make(source(legend="${labels.pod} proof failed"))
        self.assertEqual(
            widget(dashboard, "Chart")["xyChart"]["dataSets"][0]["legendTemplate"],
            "${labels.location} ${labels.pod} proof failed",
        )

    def test_moves_queries_and_annotations_to_the_chart_namespace_without_a_cluster(self):
        dashboard = make(source())
        self.assertEqual(
            widget(dashboard, "Restarts")["scorecard"]["timeSeriesQuery"]["prometheusQuery"],
            'sum(kubernetes_io:container_restart_count{namespace_name="starknet-l1"})',
        )
        self.assertEqual(
            dashboard["annotations"]["eventAnnotations"][0]["filter"],
            'resource.labels.namespace_name="starknet-l1"',
        )
        self.assertEqual(dashboard["displayName"], "Starknet L1 testnet")

    def test_names_the_region_in_the_first_column_of_a_table_of_pods(self):
        dashboard = make(source())
        self.assertEqual(
            widget(dashboard, "Processes")["timeSeriesTable"]["columnSettings"],
            [
                {"column": "location", "displayName": "Region", "visible": True},
                {"column": "pod", "visible": True},
                {"column": "value", "displayName": "Peers", "visible": True},
            ],
        )

    def test_sets_the_thresholds_and_the_guide_for_three_clusters(self):
        dashboard = make(source())
        self.assertEqual(
            widget(dashboard, "Processes reporting")["scorecard"]["thresholds"],
            [{"value": 8.5, "color": "RED", "direction": "BELOW"}],
        )
        self.assertEqual(
            widget(dashboard, "Simulator backlog")["scorecard"]["thresholds"],
            [{"value": 119.5, "color": "YELLOW", "direction": "ABOVE"}],
        )
        self.assertEqual(
            widget(dashboard, "Guide")["text"]["content"],
            "Intro.\n\n" + "\n".join(CHART_GUIDE_SENTENCES),
        )

    def test_leaves_the_source_unchanged(self):
        original = source()
        unchanged = json.loads(json.dumps(original))
        make(original)
        self.assertEqual(original, unchanged)

    def test_refuses_a_guide_without_a_sentence_it_replaces(self):
        with self.assertRaisesRegex(DashboardError, "0 copies"):
            make(source(guide=GUIDE.replace(SOURCE_GUIDE_SENTENCES[1], "Reworded.")))

    def test_refuses_a_guide_with_a_sentence_twice(self):
        with self.assertRaisesRegex(DashboardError, "2 copies"):
            make(source(guide=GUIDE + "\n" + SOURCE_GUIDE_SENTENCES[0]))

    def test_refuses_an_annotation_that_names_no_cluster(self):
        dashboard = source()
        [annotation] = dashboard["annotations"]["eventAnnotations"]
        annotation["filter"] = 'resource.labels.namespace_name="starknet-pq"'
        with self.assertRaisesRegex(DashboardError, "names no cluster"):
            make(dashboard)

    def test_refuses_a_dashboard_without_the_processes_number(self):
        dashboard = source()
        widget(dashboard, "Processes reporting")["title"] = "Processes"
        with self.assertRaisesRegex(DashboardError, "0 of the number"):
            make(dashboard)

    def test_refuses_a_threshold_that_looks_the_other_way(self):
        dashboard = source()
        [threshold] = widget(dashboard, "Simulator backlog")["scorecard"]["thresholds"]
        threshold["direction"] = "BELOW"
        with self.assertRaisesRegex(DashboardError, "'Simulator backlog' no longer looks above"):
            make(dashboard)

    def test_refuses_a_dashboard_without_a_table_of_pods(self):
        dashboard = source()
        [pod_column, _] = widget(dashboard, "Processes")["timeSeriesTable"]["columnSettings"]
        pod_column["column"] = "instance"
        with self.assertRaisesRegex(DashboardError, "no table has a pod column"):
            make(dashboard)

    def test_accepts_a_namespace_that_starts_with_the_source_namespace(self):
        with mock.patch.object(helm_dashboard, "NAMESPACE", "starknet-pq-staging"):
            dashboard = make(source())
        self.assertEqual(
            dashboard["annotations"]["eventAnnotations"][0]["filter"],
            'resource.labels.namespace_name="starknet-pq-staging"',
        )

    def test_refuses_queries_without_a_pod_grouping(self):
        dashboard = source(queries=["max(spq_peers)"])
        [data_set] = widget(dashboard, "Processes")["timeSeriesTable"]["dataSets"]
        data_set["timeSeriesQuery"]["prometheusQuery"] = "max(spq_peers)"
        with self.assertRaisesRegex(DashboardError, "grouping"):
            make(dashboard)

    def test_rewrites_the_queries_and_legends_of_any_kind_of_widget(self):
        dashboard = source()
        pie_chart = {
            "dataSets": [
                {
                    "sliceNameTemplate": "${labels.pod}",
                    "timeSeriesQuery": {"prometheusQuery": "max by (pod) (spq_peers)"},
                }
            ]
        }
        pie_tile = {"widget": {"title": "Pie", "pieChart": pie_chart}}
        dashboard["mosaicLayout"]["tiles"].append(pie_tile)
        self.assertEqual(
            widget(make(dashboard), "Pie")["pieChart"]["dataSets"],
            [
                {
                    "sliceNameTemplate": "${labels.location} ${labels.pod}",
                    "timeSeriesQuery": {"prometheusQuery": "max by (location, pod) (spq_peers)"},
                }
            ],
        )

    def test_refuses_a_query_that_is_not_promql(self):
        dashboard = source()
        widget(dashboard, "Restarts")["scorecard"]["timeSeriesQuery"] = {
            "timeSeriesQueryLanguage": "fetch k8s_container | group_by [pod]"
        }
        with self.assertRaisesRegex(DashboardError, "not in PromQL"):
            make(dashboard)

    def test_refuses_a_query_with_a_comment(self):
        queries = ["max by (pod) (spq_peers)", "max by (pod # one per process\n) (spq_pool_txs)"]
        with self.assertRaisesRegex(DashboardError, "comment"):
            make(source(queries=queries))

    def test_refuses_a_pod_grouping_it_does_not_rewrite(self):
        queries = ["max by (pod) (spq_peers)", 'max by ("pod") (spq_pool_txs)']
        with self.assertRaisesRegex(DashboardError, "names pod without location"):
            make(source(queries=queries))

    def test_accepts_groupings_that_keep_pod_without_naming_it(self):
        queries = [
            "max by (pod) (spq_peers)",
            "sum without (instance) (spq_messages) / ignoring (message) group_left (pod) spq_info",
        ]
        self.assertEqual(chart_queries(make(source(queries=queries)))[1], queries[1])

    def test_refuses_a_source_threshold_that_moved(self):
        for title, moved in [("Processes reporting", 7.5), ("Simulator backlog", 239.5)]:
            with self.subTest(title=title):
                dashboard = source()
                [threshold] = widget(dashboard, title)["scorecard"]["thresholds"]
                threshold["value"] = moved
                with self.assertRaisesRegex(DashboardError, f"{title!r} turns at {moved}"):
                    make(dashboard)

    def test_refuses_a_namespace_it_does_not_replace(self):
        staging = '"starknet-pq-staging"'
        in_query = source(queries=[f"max by (pod) (spq_peers{{namespace={staging}}})"])
        in_annotation = source()
        [annotation] = in_annotation["annotations"]["eventAnnotations"]
        annotation["filter"] += f" OR resource.labels.namespace_name={staging}"
        for name, dashboard in [("query", in_query), ("annotation", in_annotation)]:
            with self.subTest(name):
                with self.assertRaisesRegex(DashboardError, "starknet-pq-staging"):
                    make(dashboard)

    def test_refuses_a_source_name_at_the_start_of_a_guide_line(self):
        with self.assertRaisesRegex(DashboardError, "'starknet-pq' is left"):
            make(source(guide=GUIDE + "\nstarknet-pq is the devnet's namespace."))

    def test_refuses_a_source_name_it_does_not_replace(self):
        dashboard = source()
        widget(dashboard, "Chart")["title"] = "Pods of starknet-pq"
        with self.assertRaisesRegex(DashboardError, "'starknet-pq' is left"):
            make(dashboard)

    def test_refuses_a_source_name_in_a_key(self):
        dashboard = source()
        dashboard["labels"] = {"starknet-pq": ""}
        with self.assertRaisesRegex(DashboardError, "'starknet-pq' is left"):
            make(dashboard)


class CommandTest(unittest.TestCase):
    def run_script(self, root, *arguments):
        return subprocess.run(
            [sys.executable, str(SCRIPT), *arguments, str(root)], capture_output=True, text=True
        )

    def test_check_passes_on_the_file_it_writes_and_fails_on_a_stale_one(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / helm_dashboard.SOURCE).parent.mkdir(parents=True)
            (root / helm_dashboard.TARGET).parent.mkdir(parents=True)
            (root / helm_dashboard.SOURCE).write_text(json.dumps(source()), encoding="utf-8")
            self.assertEqual(self.run_script(root, "--check").returncode, 1)
            self.assertEqual(self.run_script(root).returncode, 0)
            self.assertEqual(self.run_script(root, "--check").returncode, 0)
            stale = source(queries=["max by (pod) (spq_pool_txs)"])
            (root / helm_dashboard.SOURCE).write_text(json.dumps(stale), encoding="utf-8")
            failed = self.run_script(root, "--check")
            self.assertEqual(failed.returncode, 1)
            self.assertIn("is not generated from", failed.stderr)

    def test_names_the_source_change_it_cannot_handle(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / helm_dashboard.SOURCE).parent.mkdir(parents=True)
            reworded = json.dumps(source(guide="Reworded."))
            (root / helm_dashboard.SOURCE).write_text(reworded, encoding="utf-8")
            failed = self.run_script(root)
            self.assertEqual(failed.returncode, 1)
            self.assertIn("update helm_dashboard.py", failed.stderr)
            self.assertFalse((root / helm_dashboard.TARGET).exists())


if __name__ == "__main__":
    unittest.main()
