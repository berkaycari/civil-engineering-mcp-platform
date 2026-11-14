use cemp_primavera::{read_and_map_xer_bytes, XerReadOptions};
use std::fmt::Write as _;
use std::time::Instant;

fn generate_synthetic_xer(activity_count: usize) -> String {
    let mut out = String::with_capacity(activity_count * 120 + 1024);
    out.push_str("ERMHDR\t22.12\t2026-06-01\tSyntheticGenerator\tbench\tDB\tUSD\n");
    out.push_str("%T\tCURRTYPE\n%F\tcurr_id\tcurr_short_name\n%R\t1\tUSD\n");
    out.push_str("%T\tCALENDAR\n%F\tclndr_id\tclndr_name\tclndr_type\tdefault_flag\tclndr_data\n");
    out.push_str("%R\t1\t5-Day Standard\tCA_Base\tY\t(0||CalendarData()(0||DaysOfWeek()(0||2()(0||0(s|08:00|f|16:00)()))(0||3()(0||0(s|08:00|f|16:00)()))(0||4()(0||0(s|08:00|f|16:00)()))(0||5()(0||0(s|08:00|f|16:00)()))(0||6()(0||0(s|08:00|f|16:00)()))))\n");
    out.push_str(
        "%T\tPROJECT\n%F\tproj_id\tproj_short_name\tclndr_id\tcurr_id\n%R\t1\tBENCH\t1\t1\n",
    );
    out.push_str(
        "%T\tPROJWBS\n%F\twbs_id\tproj_id\twbs_short_name\twbs_name\n%R\t10\t1\tROOT\tRoot WBS\n",
    );

    out.push_str("%T\tTASK\n%F\ttask_id\tproj_id\twbs_id\tclndr_id\ttask_code\ttask_name\ttask_type\tstatus_code\ttarget_drtn_hr_cnt\n");
    for i in 1..=activity_count {
        let _ = writeln!(
            out,
            "%R\t{i}\t1\t10\t1\tACT-{i:05}\tSynthetic Activity {i}\tTT_Task\tTK_NotStart\t8"
        );
    }

    out.push_str(
        "%T\tTASKPRED\n%F\ttask_pred_id\ttask_id\tpred_task_id\tproj_id\tpred_type\tlag_hr_cnt\n",
    );
    for i in 2..=activity_count {
        let prev = i - 1;
        let _ = writeln!(out, "%R\t{i}\t{i}\t{prev}\t1\tPR_FS\t0");
    }
    out.push_str("%E\n");
    out
}

#[test]
fn scale_read_map_and_audit_100_1000_5000_activities() {
    for &count in &[100usize, 1_000, 5_000] {
        let xer = generate_synthetic_xer(count);
        let opts = XerReadOptions::default();

        let started = Instant::now();
        let res = read_and_map_xer_bytes(xer.as_bytes(), &opts)
            .expect("synthetic scale XER reads and audits cleanly");
        let elapsed = started.elapsed();

        assert_eq!(res.model.activities.len(), count);
        assert_eq!(res.model.dependencies.len(), count - 1);
        assert!(
            res.audit.is_valid,
            "scale {count} audit errors: {:?}",
            res.audit.issues
        );
        println!(
            "[M7.5 Scale Benchmark] activities={count}, dependencies={}, elapsed_ms={:.2}",
            count - 1,
            elapsed.as_secs_f64() * 1000.0
        );
    }
}
