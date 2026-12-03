// Inspect compiled Core ML partitions from the ONNX Runtime model cache.
// Preferred device and estimated cost are static planning hints, not runtime counters.
import CoreML
import Foundation

@main struct InspectPlan {
    static func main() async throws {
        let args = CommandLine.arguments
        guard args.count >= 3 else { throw CocoaError(.fileReadInvalidFileName) }
        let config = MLModelConfiguration()
        switch args[1] {
        case "all": config.computeUnits = .all
        case "cpu-gpu": config.computeUnits = .cpuAndGPU
        case "cpu-ane": config.computeUnits = .cpuAndNeuralEngine
        default: throw CocoaError(.featureUnsupported)
        }
        if #available(macOS 15.0, *) { config.optimizationHints.specializationStrategy = .fastPrediction }
        func name(_ device: MLComputeDevice) -> String {
            switch device {
            case .cpu: return "CPU"
            case .gpu: return "GPU"
            case .neuralEngine: return "ANE"
            @unknown default: return "unknown"
            }
        }
        for path in args.dropFirst(2) {
            let url = URL(fileURLWithPath: path)
            let partition = url.deletingLastPathComponent().deletingLastPathComponent().lastPathComponent
            do {
                let plan = try await MLComputePlan.load(contentsOf: url, configuration: config)
                var counts: [String:Int] = [:]
                var costs: [String:Double] = [:]
                var ops: [String:[String:Int]] = [:]
                func walk(_ block: MLModelStructure.Program.Block) {
                    for op in block.operations {
                        if let usage = plan.deviceUsage(for: op) {
                            let device = name(usage.preferred)
                            counts[device, default: 0] += 1
                            ops[device, default: [:]][op.operatorName, default: 0] += 1
                            if let cost = plan.estimatedCost(of: op), cost.weight.isFinite { costs[device, default: 0] += cost.weight }
                        } else { counts["unreported", default: 0] += 1 }
                        for inner in op.blocks { walk(inner) }
                    }
                }
                if case .program(let program) = plan.modelStructure {
                    for function in program.functions.values { walk(function.block) }
                }
                let row: [String:Any] = ["partition": partition, "preferred_counts": counts, "estimated_cost_weight": costs, "operator_counts": ops]
                print(String(data: try JSONSerialization.data(withJSONObject: row, options: [.sortedKeys]), encoding: .utf8)!)
            } catch {
                let row = ["partition": partition, "error": String(describing: error)]
                print(String(data: try JSONSerialization.data(withJSONObject: row, options: [.sortedKeys]), encoding: .utf8)!)
            }
            fflush(stdout)
        }
    }
}
